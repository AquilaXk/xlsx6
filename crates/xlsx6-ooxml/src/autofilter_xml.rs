use std::fmt::Write;
use xlsx6_grid::{
    AutoFilterSpec, CellRect, ColorFilterSpec, CustomFilterClause, CustomFilterOp,
    CustomFiltersSpec, DateGroupItem, DateGroupingLevel, DiscreteFilters, DxfId, DynamicFilterSpec,
    DynamicFilterType, FilterColumnPredicate, FilterColumnSpec, IconSetKind, SortByKind,
    SortConditionSpec, SortStateSpec, Top10FilterSpec,
};

use crate::styles_xml::extract_self_or_open_tags;
use crate::{extract_attr, extract_tag_bodies, xml_escape, xml_unescape, xml_unescape_xstring};

fn parse_bool_attr(s: &str) -> bool {
    s == "1" || s.eq_ignore_ascii_case("true")
}

fn extract_elements<'a>(xml: &'a str, tag_name: &str) -> Vec<(&'a str, Option<&'a str>)> {
    let mut out = Vec::new();
    let open_prefix = format!("<{}", tag_name);
    let close_tag = format!("</{}>", tag_name);
    let mut cursor = xml;
    while let Some(pos) = cursor.find(&open_prefix) {
        let rest = &cursor[pos..];
        let next_ch = rest.as_bytes().get(open_prefix.len()).copied();
        if !matches!(
            next_ch,
            Some(b' ') | Some(b'>') | Some(b'/') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            cursor = &rest[open_prefix.len()..];
            continue;
        }
        let mut gt_opt = None;
        let mut quote_ch: Option<u8> = None;
        for (idx, &b) in rest.as_bytes().iter().enumerate() {
            match quote_ch {
                Some(q) => {
                    if b == q {
                        quote_ch = None;
                    }
                }
                None => {
                    if b == b'"' || b == b'\'' {
                        quote_ch = Some(b);
                    } else if b == b'>' {
                        gt_opt = Some(idx);
                        break;
                    }
                }
            }
        }
        let gt = match gt_opt {
            Some(g) => g,
            None => break,
        };
        let header = &rest[..gt];
        let self_closed = header.trim_end().ends_with('/');
        if self_closed {
            out.push((header, None));
            cursor = &rest[gt + 1..];
        } else {
            let after = &rest[gt + 1..];
            if let Some(end) = after.find(&close_tag) {
                out.push((header, Some(&after[..end])));
                cursor = &after[end + close_tag.len()..];
            } else {
                out.push((header, None));
                cursor = after;
            }
        }
    }
    out
}

pub fn parse_worksheet_filter_mode(xml: &str) -> bool {
    extract_self_or_open_tags(xml, "<sheetPr")
        .into_iter()
        .next()
        .and_then(|t| extract_attr(t, "filterMode"))
        .map(parse_bool_attr)
        .unwrap_or(false)
}

pub fn parse_worksheet_auto_filter(xml: &str) -> Option<AutoFilterSpec> {
    let filter_mode = parse_worksheet_filter_mode(xml);
    let (af_hdr, af_body_opt) = extract_elements(xml, "autoFilter").into_iter().next()?;
    let range = extract_attr(af_hdr, "ref").and_then(|r| CellRect::from_a1_range(r).ok())?;
    let uid = extract_attr(af_hdr, "xr:uid").map(xml_unescape);
    let af_body = af_body_opt.unwrap_or("");

    let mut columns = Vec::new();
    for (fc_hdr, fc_body_opt) in extract_elements(af_body, "filterColumn") {
        let col_id = match extract_attr(fc_hdr, "colId").and_then(|s| s.parse::<u16>().ok()) {
            Some(c) => c,
            None => continue,
        };
        let hidden_button = extract_attr(fc_hdr, "hiddenButton")
            .map(parse_bool_attr)
            .unwrap_or(false);
        let show_button = extract_attr(fc_hdr, "showButton")
            .map(parse_bool_attr)
            .unwrap_or(true);
        let fc_body = fc_body_opt.unwrap_or("");

        let predicate = if let Some((fl_hdr, fl_body_opt)) =
            extract_elements(fc_body, "filters").into_iter().next()
        {
            let blank = extract_attr(fl_hdr, "blank")
                .map(parse_bool_attr)
                .unwrap_or(false);
            let fl_body = fl_body_opt.unwrap_or("");
            let mut values = Vec::new();
            for ftag in extract_self_or_open_tags(fl_body, "<filter") {
                if let Some(v) = extract_attr(ftag, "val") {
                    values.push(xml_unescape_xstring(v));
                }
            }
            let mut date_groups = Vec::new();
            for dtag in extract_self_or_open_tags(fl_body, "<dateGroupItem") {
                if let Some(grp) = extract_attr(dtag, "dateTimeGrouping")
                    .and_then(DateGroupingLevel::from_ooxml_str)
                {
                    if let Some(yr) = extract_attr(dtag, "year").and_then(|s| s.parse::<i32>().ok())
                    {
                        date_groups.push(DateGroupItem {
                            grouping: grp,
                            year: yr,
                            month: extract_attr(dtag, "month").and_then(|s| s.parse::<u32>().ok()),
                            day: extract_attr(dtag, "day").and_then(|s| s.parse::<u32>().ok()),
                            hour: extract_attr(dtag, "hour").and_then(|s| s.parse::<u32>().ok()),
                            minute: extract_attr(dtag, "minute")
                                .and_then(|s| s.parse::<u32>().ok()),
                            second: extract_attr(dtag, "second")
                                .and_then(|s| s.parse::<u32>().ok()),
                        });
                    }
                }
            }
            Some(FilterColumnPredicate::Values(DiscreteFilters {
                blank,
                values,
                date_groups,
            }))
        } else if let Some((cf_hdr, cf_body_opt)) = extract_elements(fc_body, "customFilters")
            .into_iter()
            .next()
        {
            let and_join = extract_attr(cf_hdr, "and")
                .map(parse_bool_attr)
                .unwrap_or(false);
            let cf_body = cf_body_opt.unwrap_or("");
            let mut clauses = Vec::new();
            for ctag in extract_self_or_open_tags(cf_body, "<customFilter") {
                let op = extract_attr(ctag, "operator")
                    .and_then(CustomFilterOp::from_ooxml_str)
                    .unwrap_or(CustomFilterOp::Equal);
                let val = extract_attr(ctag, "val")
                    .map(xml_unescape_xstring)
                    .unwrap_or_default();
                clauses.push(CustomFilterClause { operator: op, val });
            }
            Some(FilterColumnPredicate::Custom(CustomFiltersSpec {
                and_join,
                clauses,
            }))
        } else if let Some(dtag) = extract_self_or_open_tags(fc_body, "<dynamicFilter")
            .into_iter()
            .next()
        {
            let kind = extract_attr(dtag, "type")
                .and_then(DynamicFilterType::from_ooxml_str)
                .unwrap_or(DynamicFilterType::Null);
            let val = extract_attr(dtag, "val").and_then(|s| s.parse::<f64>().ok());
            let max_val = extract_attr(dtag, "maxVal").and_then(|s| s.parse::<f64>().ok());
            Some(FilterColumnPredicate::Dynamic(DynamicFilterSpec {
                kind,
                val,
                max_val,
            }))
        } else if let Some(ttag) = extract_self_or_open_tags(fc_body, "<top10")
            .into_iter()
            .next()
        {
            let top = extract_attr(ttag, "top")
                .map(parse_bool_attr)
                .unwrap_or(true);
            let percent = extract_attr(ttag, "percent")
                .map(parse_bool_attr)
                .unwrap_or(false);
            let val = extract_attr(ttag, "val")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(10.0);
            let filter_val = extract_attr(ttag, "filterVal").and_then(|s| s.parse::<f64>().ok());
            Some(FilterColumnPredicate::Top10(Top10FilterSpec {
                top,
                percent,
                val,
                filter_val,
            }))
        } else if let Some(ctag) = extract_self_or_open_tags(fc_body, "<colorFilter")
            .into_iter()
            .next()
        {
            let dxf_id = extract_attr(ctag, "dxfId")
                .and_then(|s| s.parse::<u32>().ok())
                .map(DxfId);
            let cell_color = extract_attr(ctag, "cellColor")
                .map(parse_bool_attr)
                .unwrap_or(true);
            Some(FilterColumnPredicate::Color(ColorFilterSpec {
                dxf_id,
                cell_color,
            }))
        } else if let Some(itag) = extract_self_or_open_tags(fc_body, "<iconFilter")
            .into_iter()
            .next()
        {
            let icon_set = extract_attr(itag, "iconSet")
                .and_then(IconSetKind::from_ooxml_str)
                .unwrap_or(IconSetKind::TrafficLights3Unrimmed);
            let icon_id = extract_attr(itag, "iconId").and_then(|s| s.parse::<u8>().ok());
            Some(FilterColumnPredicate::Icon { icon_set, icon_id })
        } else {
            None
        };

        columns.push(FilterColumnSpec {
            col_id,
            hidden_button,
            show_button,
            predicate,
        });
    }

    let sort_state = extract_elements(af_body, "sortState")
        .into_iter()
        .next()
        .and_then(|(ss_hdr, ss_body_opt)| {
            let sr = extract_attr(ss_hdr, "ref").and_then(|r| CellRect::from_a1_range(r).ok())?;
            let case_sensitive = extract_attr(ss_hdr, "caseSensitive")
                .map(parse_bool_attr)
                .unwrap_or(false);
            let column_sort = extract_attr(ss_hdr, "columnSort")
                .map(parse_bool_attr)
                .unwrap_or(false);
            let ss_body = ss_body_opt.unwrap_or("");
            let mut conditions = Vec::new();
            for sctag in extract_self_or_open_tags(ss_body, "<sortCondition") {
                if let Some(cr) =
                    extract_attr(sctag, "ref").and_then(|r| CellRect::from_a1_range(r).ok())
                {
                    let descending = extract_attr(sctag, "descending")
                        .map(parse_bool_attr)
                        .unwrap_or(false);
                    let sort_by = extract_attr(sctag, "sortBy")
                        .map(SortByKind::from_ooxml_str)
                        .unwrap_or(SortByKind::Value);
                    let dxf_id = extract_attr(sctag, "dxfId")
                        .and_then(|s| s.parse::<u32>().ok())
                        .map(DxfId);
                    let icon_set =
                        extract_attr(sctag, "iconSet").and_then(IconSetKind::from_ooxml_str);
                    let icon_id = extract_attr(sctag, "iconId").and_then(|s| s.parse::<u8>().ok());
                    let custom_list = extract_attr(sctag, "customList").map(xml_unescape);
                    conditions.push(SortConditionSpec {
                        range: cr,
                        descending,
                        sort_by,
                        dxf_id,
                        icon_set,
                        icon_id,
                        custom_list,
                    });
                }
            }
            let _ = extract_tag_bodies(ss_body, "<sortCondition", "</sortCondition>");
            Some(SortStateSpec {
                range: sr,
                case_sensitive,
                column_sort,
                conditions,
            })
        });

    Some(AutoFilterSpec {
        range,
        filter_mode: filter_mode || columns.iter().any(|c| c.predicate.is_some()),
        columns,
        sort_state,
        uid,
    })
}

pub fn write_worksheet_auto_filter(xml: &mut String, af: &AutoFilterSpec) {
    let _ = write!(xml, "<autoFilter ref=\"{}\"", af.range.to_a1_range());
    if af.columns.is_empty() && af.sort_state.is_none() {
        xml.push_str("/>");
        return;
    }
    xml.push('>');

    for fc in &af.columns {
        let _ = write!(xml, "<filterColumn colId=\"{}\"", fc.col_id);
        if fc.hidden_button {
            xml.push_str(" hiddenButton=\"1\"");
        }
        if !fc.show_button {
            xml.push_str(" showButton=\"0\"");
        }
        match &fc.predicate {
            None => {
                xml.push_str("/>");
            }
            Some(pred) => {
                xml.push('>');
                match pred {
                    FilterColumnPredicate::Values(df) => {
                        xml.push_str("<filters");
                        if df.blank {
                            xml.push_str(" blank=\"1\"");
                        }
                        if df.values.is_empty() && df.date_groups.is_empty() {
                            xml.push_str("/>");
                        } else {
                            xml.push('>');
                            for v in &df.values {
                                let _ = write!(xml, "<filter val=\"{}\"/>", xml_escape(v));
                            }
                            for dg in &df.date_groups {
                                let _ = write!(xml, "<dateGroupItem year=\"{}\"", dg.year);
                                if let Some(m) = dg.month {
                                    let _ = write!(xml, " month=\"{}\"", m);
                                }
                                if let Some(d) = dg.day {
                                    let _ = write!(xml, " day=\"{}\"", d);
                                }
                                if let Some(h) = dg.hour {
                                    let _ = write!(xml, " hour=\"{}\"", h);
                                }
                                if let Some(mi) = dg.minute {
                                    let _ = write!(xml, " minute=\"{}\"", mi);
                                }
                                if let Some(s) = dg.second {
                                    let _ = write!(xml, " second=\"{}\"", s);
                                }
                                let _ = write!(
                                    xml,
                                    " dateTimeGrouping=\"{}\"/>",
                                    dg.grouping.as_ooxml_str()
                                );
                            }
                            xml.push_str("</filters>");
                        }
                    }
                    FilterColumnPredicate::Custom(cf) => {
                        xml.push_str("<customFilters");
                        if cf.and_join {
                            xml.push_str(" and=\"1\"");
                        }
                        xml.push('>');
                        for cl in &cf.clauses {
                            if cl.operator == CustomFilterOp::Equal {
                                let _ =
                                    write!(xml, "<customFilter val=\"{}\"/>", xml_escape(&cl.val));
                            } else {
                                let _ = write!(
                                    xml,
                                    "<customFilter operator=\"{}\" val=\"{}\"/>",
                                    cl.operator.as_ooxml_str(),
                                    xml_escape(&cl.val)
                                );
                            }
                        }
                        xml.push_str("</customFilters>");
                    }
                    FilterColumnPredicate::Dynamic(ds) => {
                        let _ = write!(xml, "<dynamicFilter type=\"{}\"", ds.kind.as_ooxml_str());
                        if let Some(v) = ds.val {
                            let _ = write!(xml, " val=\"{}\"", v);
                        }
                        if let Some(mv) = ds.max_val {
                            let _ = write!(xml, " maxVal=\"{}\"", mv);
                        }
                        xml.push_str("/>");
                    }
                    FilterColumnPredicate::Top10(t10) => {
                        xml.push_str("<top10");
                        if !t10.top {
                            xml.push_str(" top=\"0\"");
                        }
                        if t10.percent {
                            xml.push_str(" percent=\"1\"");
                        }
                        let _ = write!(xml, " val=\"{}\"", t10.val);
                        if let Some(fv) = t10.filter_val {
                            let _ = write!(xml, " filterVal=\"{}\"", fv);
                        }
                        xml.push_str("/>");
                    }
                    FilterColumnPredicate::Color(cs) => {
                        xml.push_str("<colorFilter");
                        if let Some(id) = cs.dxf_id {
                            let _ = write!(xml, " dxfId=\"{}\"", id.0);
                        }
                        if !cs.cell_color {
                            xml.push_str(" cellColor=\"0\"");
                        }
                        xml.push_str("/>");
                    }
                    FilterColumnPredicate::Icon { icon_set, icon_id } => {
                        let _ = write!(xml, "<iconFilter iconSet=\"{}\"", icon_set.as_ooxml_str());
                        if let Some(iid) = icon_id {
                            let _ = write!(xml, " iconId=\"{}\"", iid);
                        }
                        xml.push_str("/>");
                    }
                }
                xml.push_str("</filterColumn>");
            }
        }
    }

    if let Some(ref ss) = af.sort_state {
        let _ = write!(xml, "<sortState ref=\"{}\"", ss.range.to_a1_range());
        if ss.case_sensitive {
            xml.push_str(" caseSensitive=\"1\"");
        }
        if ss.column_sort {
            xml.push_str(" columnSort=\"1\"");
        }
        if ss.conditions.is_empty() {
            xml.push_str("/>");
        } else {
            xml.push('>');
            for sc in &ss.conditions {
                xml.push_str("<sortCondition");
                if sc.descending {
                    xml.push_str(" descending=\"1\"");
                }
                if sc.sort_by != SortByKind::Value {
                    let _ = write!(xml, " sortBy=\"{}\"", sc.sort_by.as_ooxml_str());
                }
                let _ = write!(xml, " ref=\"{}\"", sc.range.to_a1_range());
                if let Some(did) = sc.dxf_id {
                    let _ = write!(xml, " dxfId=\"{}\"", did.0);
                }
                if let Some(iset) = sc.icon_set {
                    let _ = write!(xml, " iconSet=\"{}\"", iset.as_ooxml_str());
                }
                if let Some(iid) = sc.icon_id {
                    let _ = write!(xml, " iconId=\"{}\"", iid);
                }
                if let Some(ref cl) = sc.custom_list {
                    let _ = write!(xml, " customList=\"{}\"", xml_escape(cl));
                }
                xml.push_str("/>");
            }
            xml.push_str("</sortState>");
        }
    }

    xml.push_str("</autoFilter>");
}
