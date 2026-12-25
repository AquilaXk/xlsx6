use std::collections::HashMap;
use std::fmt::Write;

use xlsx6_grid::{
    AboveAverageSpec, CellIsOperator, CfRule, CfRuleKind, CfTextOperator, CfTimePeriod, Cfvo,
    CfvoType, ColorScaleSpec, ColorSpec, ConditionalFormattingBlock, CustomCfIcon,
    DataBarAxisPosition, DataBarDirection, DataBarSpec, DxfId, IconSetKind, IconSetSpec, Sqref,
    ThemePalette, Top10Spec,
};

use crate::styles_xml::{extract_self_or_open_tags, parse_color_attrs_pub, write_color_tag_ns};
use crate::{extract_attr, extract_tag_bodies, xml_escape, xml_unescape, xml_unescape_xstring};

#[derive(Debug, Clone)]
struct X14DataBarExt {
    min_cfvo: Option<Cfvo>,
    max_cfvo: Option<Cfvo>,
    min_length_pct: Option<u8>,
    max_length_pct: Option<u8>,
    border: Option<bool>,
    gradient: Option<bool>,
    negative_fill_same_as_positive: Option<bool>,
    negative_border_same_as_positive: Option<bool>,
    direction: Option<DataBarDirection>,
    axis_position: Option<DataBarAxisPosition>,
    border_color: Option<ColorSpec>,
    negative_fill_color: Option<ColorSpec>,
    negative_border_color: Option<ColorSpec>,
    axis_color: Option<ColorSpec>,
}

fn parse_xml_bool(val: &str) -> bool {
    val == "1" || val.eq_ignore_ascii_case("true")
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

fn parse_standard_cfvos(parent_body: &str) -> Vec<Cfvo> {
    let mut out = Vec::new();
    for (hdr, body_opt) in extract_elements(parent_body, "cfvo") {
        let kind = extract_attr(hdr, "type")
            .and_then(CfvoType::from_ooxml_str)
            .unwrap_or(CfvoType::Percent);
        let mut val = extract_attr(hdr, "val").map(xml_unescape_xstring);
        if val.is_none() {
            if let Some(b) = body_opt {
                if let Some(f) = extract_tag_bodies(b, "<xm:f", "</xm:f>").into_iter().next() {
                    val = Some(xml_unescape_xstring(f.trim()));
                }
            }
        }
        let gte = extract_attr(hdr, "gte").map(parse_xml_bool).unwrap_or(true);
        out.push(Cfvo { kind, val, gte });
    }
    out
}

fn parse_x14_cfvos(parent_body: &str) -> Vec<Cfvo> {
    let mut out = Vec::new();
    for (hdr, body_opt) in extract_elements(parent_body, "x14:cfvo") {
        let kind = extract_attr(hdr, "type")
            .and_then(CfvoType::from_ooxml_str)
            .unwrap_or(CfvoType::Percent);
        let mut val = extract_attr(hdr, "val").map(xml_unescape_xstring);
        if val.is_none() {
            if let Some(b) = body_opt {
                if let Some(f) = extract_tag_bodies(b, "<xm:f", "</xm:f>").into_iter().next() {
                    val = Some(xml_unescape_xstring(f.trim()));
                }
            }
        }
        let gte = extract_attr(hdr, "gte").map(parse_xml_bool).unwrap_or(true);
        out.push(Cfvo { kind, val, gte });
    }
    out
}

fn parse_x14_extensions(
    xml: &str,
) -> (
    HashMap<String, X14DataBarExt>,
    Vec<ConditionalFormattingBlock>,
) {
    let mut databars = HashMap::new();
    let mut standalone_blocks = Vec::new();

    for ext_cfs in extract_tag_bodies(
        xml,
        "<x14:conditionalFormattings",
        "</x14:conditionalFormattings>",
    ) {
        for cf_body in extract_tag_bodies(
            ext_cfs,
            "<x14:conditionalFormatting",
            "</x14:conditionalFormatting>",
        ) {
            let sqref_opt = extract_tag_bodies(cf_body, "<xm:sqref", "</xm:sqref>")
                .into_iter()
                .next()
                .and_then(|s| Sqref::from_sqref_str(s.trim()).ok());

            let mut block_rules = Vec::new();
            for (rule_hdr, rule_body_opt) in extract_elements(cf_body, "x14:cfRule") {
                let rtype = extract_attr(rule_hdr, "type").unwrap_or("");
                let guid = extract_attr(rule_hdr, "id").map(xml_unescape);
                let prio_opt =
                    extract_attr(rule_hdr, "priority").and_then(|p| p.parse::<u32>().ok());
                let rule_body = rule_body_opt.unwrap_or("");

                if rtype == "dataBar" && prio_opt.is_none() {
                    if let Some((db_hdr, db_body_opt)) = extract_elements(rule_body, "x14:dataBar")
                        .into_iter()
                        .next()
                    {
                        let db_body = db_body_opt.unwrap_or("");
                        let cfvos = parse_x14_cfvos(db_body);
                        let ext = X14DataBarExt {
                            min_cfvo: cfvos.first().cloned(),
                            max_cfvo: cfvos.get(1).cloned(),
                            min_length_pct: extract_attr(db_hdr, "minLength")
                                .and_then(|s| s.parse::<u8>().ok()),
                            max_length_pct: extract_attr(db_hdr, "maxLength")
                                .and_then(|s| s.parse::<u8>().ok()),
                            border: extract_attr(db_hdr, "border").map(parse_xml_bool),
                            gradient: extract_attr(db_hdr, "gradient").map(parse_xml_bool),
                            negative_fill_same_as_positive: extract_attr(
                                db_hdr,
                                "negativeBarColorSameAsPositive",
                            )
                            .map(parse_xml_bool),
                            negative_border_same_as_positive: extract_attr(
                                db_hdr,
                                "negativeBarBorderColorSameAsPositive",
                            )
                            .map(parse_xml_bool),
                            direction: extract_attr(db_hdr, "direction")
                                .map(DataBarDirection::from_ooxml_str),
                            axis_position: extract_attr(db_hdr, "axisPosition")
                                .map(DataBarAxisPosition::from_ooxml_str),
                            border_color: extract_self_or_open_tags(db_body, "<x14:borderColor")
                                .into_iter()
                                .next()
                                .map(parse_color_attrs_pub),
                            negative_fill_color: extract_self_or_open_tags(
                                db_body,
                                "<x14:negativeFillColor",
                            )
                            .into_iter()
                            .next()
                            .map(parse_color_attrs_pub),
                            negative_border_color: extract_self_or_open_tags(
                                db_body,
                                "<x14:negativeBorderColor",
                            )
                            .into_iter()
                            .next()
                            .map(parse_color_attrs_pub),
                            axis_color: extract_self_or_open_tags(db_body, "<x14:axisColor")
                                .into_iter()
                                .next()
                                .map(parse_color_attrs_pub),
                        };
                        if let Some(id) = guid {
                            databars.insert(id, ext);
                        }
                    }
                } else if rtype == "iconSet" {
                    if let Some((is_hdr, is_body_opt)) = extract_elements(rule_body, "x14:iconSet")
                        .into_iter()
                        .next()
                    {
                        let is_body = is_body_opt.unwrap_or("");
                        let set = extract_attr(is_hdr, "iconSet")
                            .and_then(IconSetKind::from_ooxml_str)
                            .unwrap_or(IconSetKind::TrafficLights3Unrimmed);
                        let show_value = extract_attr(is_hdr, "showValue")
                            .map(parse_xml_bool)
                            .unwrap_or(true);
                        let reverse = extract_attr(is_hdr, "reverse")
                            .map(parse_xml_bool)
                            .unwrap_or(false);
                        let cfvos = parse_x14_cfvos(is_body);
                        let is_custom = extract_attr(is_hdr, "custom")
                            .map(parse_xml_bool)
                            .unwrap_or(false);
                        let mut custom_icons = Vec::new();
                        if is_custom {
                            for ic_tag in extract_self_or_open_tags(is_body, "<x14:cfIcon") {
                                let cset = extract_attr(ic_tag, "iconSet")
                                    .and_then(IconSetKind::from_ooxml_str)
                                    .unwrap_or(IconSetKind::NoIcons);
                                let cid = if cset == IconSetKind::NoIcons {
                                    None
                                } else {
                                    extract_attr(ic_tag, "iconId")
                                        .and_then(|s| s.parse::<u8>().ok())
                                };
                                custom_icons.push(CustomCfIcon {
                                    icon_set: cset,
                                    icon_id: cid,
                                });
                            }
                        }
                        let mut rule = CfRule::new(
                            prio_opt.unwrap_or(1),
                            CfRuleKind::IconSet(IconSetSpec {
                                set,
                                cfvos,
                                show_value,
                                reverse,
                                custom_icons,
                            }),
                            None,
                        );
                        rule.guid = guid;
                        block_rules.push(rule);
                    }
                }
            }

            if !block_rules.is_empty() {
                if let Some(sqref) = sqref_opt {
                    standalone_blocks.push(ConditionalFormattingBlock {
                        sqref,
                        rules: block_rules,
                        is_x14_only: true,
                    });
                }
            }
        }
    }

    (databars, standalone_blocks)
}

pub fn parse_worksheet_conditional_formatting(xml: &str) -> Vec<ConditionalFormattingBlock> {
    let (x14_databars, mut x14_standalone) = parse_x14_extensions(xml);
    let mut blocks = Vec::new();
    for (cf_hdr, cf_body_opt) in extract_elements(xml, "conditionalFormatting") {
        let sqref = match extract_attr(cf_hdr, "sqref").and_then(|s| Sqref::from_sqref_str(s).ok())
        {
            Some(sq) => sq,
            None => continue,
        };
        let cf_body = match cf_body_opt {
            Some(b) => b,
            None => continue,
        };

        let mut rules = Vec::new();
        for (r_hdr, r_body_opt) in extract_elements(cf_body, "cfRule") {
            let rtype = extract_attr(r_hdr, "type").unwrap_or("expression");
            let dxf_id = extract_attr(r_hdr, "dxfId")
                .and_then(|s| s.parse::<u32>().ok())
                .map(DxfId);
            let priority = extract_attr(r_hdr, "priority")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or((rules.len() + 1) as u32);
            let stop_if_true = extract_attr(r_hdr, "stopIfTrue")
                .map(parse_xml_bool)
                .unwrap_or(false);
            let r_body = r_body_opt.unwrap_or("");

            let formulas: Vec<String> = extract_tag_bodies(r_body, "<formula", "</formula>")
                .into_iter()
                .map(|f| xml_unescape_xstring(f.trim()))
                .collect();

            let x14_guid = extract_tag_bodies(r_body, "<x14:id", "</x14:id>")
                .into_iter()
                .next()
                .map(|g| xml_unescape(g.trim()));

            let kind_opt = match rtype {
                "cellIs" => {
                    let op = extract_attr(r_hdr, "operator")
                        .and_then(CellIsOperator::from_ooxml_str)
                        .unwrap_or(CellIsOperator::Equal);
                    Some(CfRuleKind::CellIs {
                        operator: op,
                        formulas,
                    })
                }
                "expression" => Some(CfRuleKind::Expression {
                    formula: formulas.into_iter().next().unwrap_or_default(),
                }),
                "duplicateValues" => Some(CfRuleKind::DuplicateValues),
                "uniqueValues" => Some(CfRuleKind::UniqueValues),
                "top10" => {
                    let rank = extract_attr(r_hdr, "rank")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(10);
                    let percent = extract_attr(r_hdr, "percent")
                        .map(parse_xml_bool)
                        .unwrap_or(false);
                    let bottom = extract_attr(r_hdr, "bottom")
                        .map(parse_xml_bool)
                        .unwrap_or(false);
                    Some(CfRuleKind::Top10(Top10Spec {
                        rank,
                        percent,
                        bottom,
                    }))
                }
                "aboveAverage" => {
                    let above = extract_attr(r_hdr, "aboveAverage")
                        .map(parse_xml_bool)
                        .unwrap_or(true);
                    let equal_average = extract_attr(r_hdr, "equalAverage")
                        .map(parse_xml_bool)
                        .unwrap_or(false);
                    let std_dev = extract_attr(r_hdr, "stdDev").and_then(|s| s.parse::<u8>().ok());
                    Some(CfRuleKind::AboveAverage(AboveAverageSpec {
                        above,
                        equal_average,
                        std_dev,
                    }))
                }
                "containsText" | "notContainsText" | "beginsWith" | "endsWith" => {
                    let op = extract_attr(r_hdr, "operator")
                        .and_then(CfTextOperator::from_ooxml_type_or_op)
                        .or_else(|| CfTextOperator::from_ooxml_type_or_op(rtype))
                        .unwrap_or(CfTextOperator::ContainsText);
                    let text = extract_attr(r_hdr, "text")
                        .map(xml_unescape_xstring)
                        .unwrap_or_default();
                    Some(CfRuleKind::TextRule {
                        operator: op,
                        text,
                        formula: formulas.into_iter().next(),
                    })
                }
                "containsBlanks" => Some(CfRuleKind::BlankErrorRule {
                    blanks: true,
                    errors: false,
                    negated: false,
                    formula: formulas.into_iter().next(),
                }),
                "notContainsBlanks" => Some(CfRuleKind::BlankErrorRule {
                    blanks: true,
                    errors: false,
                    negated: true,
                    formula: formulas.into_iter().next(),
                }),
                "containsErrors" => Some(CfRuleKind::BlankErrorRule {
                    blanks: false,
                    errors: true,
                    negated: false,
                    formula: formulas.into_iter().next(),
                }),
                "notContainsErrors" => Some(CfRuleKind::BlankErrorRule {
                    blanks: false,
                    errors: true,
                    negated: true,
                    formula: formulas.into_iter().next(),
                }),
                "timePeriod" => {
                    let period = extract_attr(r_hdr, "timePeriod")
                        .and_then(CfTimePeriod::from_ooxml_str)
                        .unwrap_or(CfTimePeriod::Today);
                    Some(CfRuleKind::TimePeriod {
                        period,
                        formula: formulas.into_iter().next(),
                    })
                }
                "colorScale" => extract_elements(r_body, "colorScale")
                    .into_iter()
                    .next()
                    .and_then(|(_, cs_body_opt)| {
                        let cs_body = cs_body_opt?;
                        let cfvos = parse_standard_cfvos(cs_body);
                        let colors: Vec<ColorSpec> = extract_self_or_open_tags(cs_body, "<color")
                            .into_iter()
                            .map(parse_color_attrs_pub)
                            .collect();
                        Some(CfRuleKind::ColorScale(ColorScaleSpec { cfvos, colors }))
                    }),
                "iconSet" => extract_elements(r_body, "iconSet")
                    .into_iter()
                    .next()
                    .and_then(|(is_hdr, is_body_opt)| {
                        let is_body = is_body_opt?;
                        let set = extract_attr(is_hdr, "iconSet")
                            .and_then(IconSetKind::from_ooxml_str)
                            .unwrap_or(IconSetKind::TrafficLights3Unrimmed);
                        let show_value = extract_attr(is_hdr, "showValue")
                            .map(parse_xml_bool)
                            .unwrap_or(true);
                        let reverse = extract_attr(is_hdr, "reverse")
                            .map(parse_xml_bool)
                            .unwrap_or(false);
                        let cfvos = parse_standard_cfvos(is_body);
                        Some(CfRuleKind::IconSet(IconSetSpec {
                            set,
                            cfvos,
                            show_value,
                            reverse,
                            custom_icons: Vec::new(),
                        }))
                    }),
                "dataBar" => extract_elements(r_body, "dataBar")
                    .into_iter()
                    .next()
                    .and_then(|(db_hdr, db_body_opt)| {
                        let db_body = db_body_opt?;
                        let cfvos = parse_standard_cfvos(db_body);
                        let min_c = cfvos.first().cloned().unwrap_or_else(Cfvo::min);
                        let max_c = cfvos.get(1).cloned().unwrap_or_else(Cfvo::max);
                        let fill_color = extract_self_or_open_tags(db_body, "<color")
                            .into_iter()
                            .next()
                            .map(parse_color_attrs_pub)
                            .unwrap_or(ColorSpec::Argb(0xFF63_8EC6));
                        let mut spec = DataBarSpec::new(min_c, max_c, fill_color);
                        if let Some(sv) = extract_attr(db_hdr, "showValue") {
                            spec.show_value = parse_xml_bool(sv);
                        }
                        if let Some(ml) =
                            extract_attr(db_hdr, "minLength").and_then(|s| s.parse::<u8>().ok())
                        {
                            spec.min_length_pct = ml;
                        }
                        if let Some(ml) =
                            extract_attr(db_hdr, "maxLength").and_then(|s| s.parse::<u8>().ok())
                        {
                            spec.max_length_pct = ml;
                        }
                        if let Some(ref gid) = x14_guid {
                            spec.x14_id = Some(gid.clone());
                            if let Some(ext) = x14_databars.get(gid) {
                                if let Some(ref mc) = ext.min_cfvo {
                                    spec.min_cfvo = mc.clone();
                                }
                                if let Some(ref xc) = ext.max_cfvo {
                                    spec.max_cfvo = xc.clone();
                                }
                                if let Some(ml) = ext.min_length_pct {
                                    spec.min_length_pct = ml;
                                }
                                if let Some(xl) = ext.max_length_pct {
                                    spec.max_length_pct = xl;
                                }
                                if let Some(b) = ext.border {
                                    spec.border = b;
                                }
                                if let Some(g) = ext.gradient {
                                    spec.gradient = g;
                                }
                                if let Some(nfs) = ext.negative_fill_same_as_positive {
                                    spec.negative_fill_same_as_positive = nfs;
                                }
                                if let Some(nbs) = ext.negative_border_same_as_positive {
                                    spec.negative_border_same_as_positive = nbs;
                                }
                                if let Some(d) = ext.direction {
                                    spec.direction = d;
                                }
                                if let Some(ap) = ext.axis_position {
                                    spec.axis_position = ap;
                                }
                                if ext.border_color.is_some() {
                                    spec.border_color = ext.border_color;
                                }
                                if ext.negative_fill_color.is_some() {
                                    spec.negative_fill_color = ext.negative_fill_color;
                                }
                                if ext.negative_border_color.is_some() {
                                    spec.negative_border_color = ext.negative_border_color;
                                }
                                if ext.axis_color.is_some() {
                                    spec.axis_color = ext.axis_color;
                                }
                            }
                        }
                        Some(CfRuleKind::DataBar(spec))
                    }),
                _ => None,
            };

            if let Some(kind) = kind_opt {
                rules.push(CfRule {
                    kind,
                    dxf_id,
                    priority,
                    stop_if_true,
                    guid: x14_guid,
                });
            }
        }

        if !rules.is_empty() {
            blocks.push(ConditionalFormattingBlock {
                sqref,
                rules,
                is_x14_only: false,
            });
        }
    }

    blocks.append(&mut x14_standalone);
    blocks
}

fn write_standard_cfvo(xml: &mut String, cfvo: &Cfvo) {
    let t = match cfvo.kind {
        CfvoType::AutoMin => "min",
        CfvoType::AutoMax => "max",
        other => other.as_ooxml_str(),
    };
    let _ = write!(xml, "<cfvo type=\"{}\"", t);
    if !matches!(
        cfvo.kind,
        CfvoType::Min | CfvoType::Max | CfvoType::AutoMin | CfvoType::AutoMax
    ) {
        if let Some(ref v) = cfvo.val {
            let _ = write!(xml, " val=\"{}\"", xml_escape(v));
        }
    }
    if !cfvo.gte {
        xml.push_str(" gte=\"0\"");
    }
    xml.push_str("/>");
}

fn write_x14_cfvo(xml: &mut String, cfvo: &Cfvo) {
    let _ = write!(xml, "<x14:cfvo type=\"{}\"", cfvo.kind.as_ooxml_str());
    if !cfvo.gte {
        xml.push_str(" gte=\"0\"");
    }
    match &cfvo.val {
        Some(v)
            if !matches!(
                cfvo.kind,
                CfvoType::Min | CfvoType::Max | CfvoType::AutoMin | CfvoType::AutoMax
            ) =>
        {
            let _ = write!(xml, "><xm:f>{}</xm:f></x14:cfvo>", xml_escape(v));
        }
        _ => {
            xml.push_str("/>");
        }
    }
}

fn rule_needs_x14_only(rule: &CfRule) -> bool {
    match &rule.kind {
        CfRuleKind::IconSet(spec) => {
            spec.set.is_x14_extension_set() || !spec.custom_icons.is_empty()
        }
        _ => false,
    }
}

pub fn write_worksheet_conditional_formatting(
    xml: &mut String,
    blocks: &[ConditionalFormattingBlock],
    theme: &ThemePalette,
) {
    for block in blocks {
        if block.is_x14_only {
            continue;
        }
        let std_rules: Vec<&CfRule> = block
            .rules
            .iter()
            .filter(|r| !rule_needs_x14_only(r))
            .collect();
        if std_rules.is_empty() {
            continue;
        }
        let _ = write!(
            xml,
            "<conditionalFormatting sqref=\"{}\">",
            xml_escape(&block.sqref.to_sqref_string())
        );
        for rule in std_rules {
            write_standard_cf_rule(xml, rule, theme);
        }
        xml.push_str("</conditionalFormatting>");
    }
}

fn write_standard_cf_rule(xml: &mut String, rule: &CfRule, theme: &ThemePalette) {
    let dxf_attr = match rule.dxf_id {
        Some(id) => format!(" dxfId=\"{}\"", id.0),
        None => String::new(),
    };
    let stop_attr = if rule.stop_if_true {
        " stopIfTrue=\"1\""
    } else {
        ""
    };

    match &rule.kind {
        CfRuleKind::CellIs { operator, formulas } => {
            let _ = write!(
                xml,
                "<cfRule type=\"cellIs\"{} priority=\"{}\"{} operator=\"{}\">",
                dxf_attr,
                rule.priority,
                stop_attr,
                operator.as_ooxml_str()
            );
            for f in formulas {
                let _ = write!(xml, "<formula>{}</formula>", xml_escape(f));
            }
            xml.push_str("</cfRule>");
        }
        CfRuleKind::Expression { formula } => {
            let _ =
                write!(xml,
                "<cfRule type=\"expression\"{} priority=\"{}\"{}><formula>{}</formula></cfRule>",
                dxf_attr,
                rule.priority,
                stop_attr,
                xml_escape(formula)
            );
        }
        CfRuleKind::DuplicateValues => {
            let _ = write!(
                xml,
                "<cfRule type=\"duplicateValues\"{} priority=\"{}\"{}/>",
                dxf_attr, rule.priority, stop_attr
            );
        }
        CfRuleKind::UniqueValues => {
            let _ = write!(
                xml,
                "<cfRule type=\"uniqueValues\"{} priority=\"{}\"{}/>",
                dxf_attr, rule.priority, stop_attr
            );
        }
        CfRuleKind::Top10(spec) => {
            let pct = if spec.percent { " percent=\"1\"" } else { "" };
            let bot = if spec.bottom { " bottom=\"1\"" } else { "" };
            let _ = write!(
                xml,
                "<cfRule type=\"top10\"{} priority=\"{}\"{}{}{} rank=\"{}\"/>",
                dxf_attr, rule.priority, stop_attr, pct, bot, spec.rank
            );
        }
        CfRuleKind::AboveAverage(spec) => {
            let ab = if !spec.above {
                " aboveAverage=\"0\""
            } else {
                ""
            };
            let eq = if spec.equal_average {
                " equalAverage=\"1\""
            } else {
                ""
            };
            let sd = match spec.std_dev {
                Some(s) => format!(" stdDev=\"{}\"", s),
                None => String::new(),
            };
            let _ = write!(
                xml,
                "<cfRule type=\"aboveAverage\"{} priority=\"{}\"{}{}{}{}/>",
                dxf_attr, rule.priority, stop_attr, ab, eq, sd
            );
        }
        CfRuleKind::TextRule {
            operator,
            text,
            formula,
        } => {
            let _ = write!(
                xml,
                "<cfRule type=\"{}\"{} priority=\"{}\"{} operator=\"{}\" text=\"{}\">",
                operator.as_ooxml_rule_type(),
                dxf_attr,
                rule.priority,
                stop_attr,
                operator.as_ooxml_operator(),
                xml_escape(text)
            );
            if let Some(f) = formula {
                let _ = write!(xml, "<formula>{}</formula>", xml_escape(f));
            }
            xml.push_str("</cfRule>");
        }
        CfRuleKind::BlankErrorRule {
            blanks,
            negated,
            formula,
            ..
        } => {
            let rtype = match (*blanks, *negated) {
                (true, false) => "containsBlanks",
                (true, true) => "notContainsBlanks",
                (false, false) => "containsErrors",
                (false, true) => "notContainsErrors",
            };
            match formula {
                Some(f) => {
                    let _ =
                        write!(xml,
                    "<cfRule type=\"{}\"{} priority=\"{}\"{}><formula>{}</formula></cfRule>",
                    rtype,
                    dxf_attr,
                    rule.priority,
                    stop_attr,
                    xml_escape(f)
                );
                }
                None => {
                    let _ = write!(
                        xml,
                        "<cfRule type=\"{}\"{} priority=\"{}\"{}/>",
                        rtype, dxf_attr, rule.priority, stop_attr
                    );
                }
            }
        }
        CfRuleKind::TimePeriod { period, formula } => {
            let _ = write!(
                xml,
                "<cfRule type=\"timePeriod\"{} priority=\"{}\"{} timePeriod=\"{}\">",
                dxf_attr,
                rule.priority,
                stop_attr,
                period.as_ooxml_str()
            );
            if let Some(f) = formula {
                let _ = write!(xml, "<formula>{}</formula>", xml_escape(f));
            }
            xml.push_str("</cfRule>");
        }
        CfRuleKind::ColorScale(spec) => {
            let _ = write!(
                xml,
                "<cfRule type=\"colorScale\" priority=\"{}\"{}><colorScale>",
                rule.priority, stop_attr
            );
            for cfvo in &spec.cfvos {
                write_standard_cfvo(xml, cfvo);
            }
            for col in &spec.colors {
                write_color_tag_ns(xml, "color", *col, theme);
            }
            xml.push_str("</colorScale></cfRule>");
        }
        CfRuleKind::IconSet(spec) => {
            let sv = if !spec.show_value {
                " showValue=\"0\""
            } else {
                ""
            };
            let rev = if spec.reverse { " reverse=\"1\"" } else { "" };
            let _ = write!(
                xml,
                "<cfRule type=\"iconSet\" priority=\"{}\"{}><iconSet iconSet=\"{}\"{}{}>",
                rule.priority,
                stop_attr,
                spec.set.as_ooxml_str(),
                sv,
                rev
            );
            for cfvo in &spec.cfvos {
                write_standard_cfvo(xml, cfvo);
            }
            xml.push_str("</iconSet></cfRule>");
        }
        CfRuleKind::DataBar(spec) => {
            let sv = if !spec.show_value {
                " showValue=\"0\""
            } else {
                ""
            };
            let _ = write!(
                xml,
                "<cfRule type=\"dataBar\" priority=\"{}\"{}><dataBar{}>",
                rule.priority, stop_attr, sv
            );
            write_standard_cfvo(xml, &spec.min_cfvo);
            write_standard_cfvo(xml, &spec.max_cfvo);
            write_color_tag_ns(xml, "color", spec.fill_color, theme);
            xml.push_str("</dataBar>");
            if let Some(gid) = spec.x14_id.as_ref().or(rule.guid.as_ref()) {
                let _ = write!(xml,
                    "<extLst><ext uri=\"{{B025F937-C7B1-47D3-B67F-A62EFF666E3E}}\" \
xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\"><x14:id>{}</x14:id></ext></extLst>",
                    xml_escape(gid)
                );
            }
            xml.push_str("</cfRule>");
        }
    }
}

pub fn write_worksheet_cf_ext_lst(
    xml: &mut String,
    blocks: &[ConditionalFormattingBlock],
    theme: &ThemePalette,
) {
    let mut ext_entries = String::new();
    for block in blocks {
        let sq = xml_escape(&block.sqref.to_sqref_string());
        for rule in &block.rules {
            match &rule.kind {
                CfRuleKind::DataBar(spec) => {
                    if let Some(gid) = spec.x14_id.as_ref().or(rule.guid.as_ref()) {
                        ext_entries.push_str(
                            "<x14:conditionalFormatting xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\">",
                        );
                        let _ = write!(ext_entries,
                            "<x14:cfRule type=\"dataBar\" id=\"{}\"><x14:dataBar minLength=\"{}\" maxLength=\"{}\"",
                            xml_escape(gid),
                            spec.min_length_pct,
                            spec.max_length_pct
                        );
                        if spec.border {
                            ext_entries.push_str(" border=\"1\"");
                        }
                        if !spec.gradient {
                            ext_entries.push_str(" gradient=\"0\"");
                        }
                        if spec.negative_fill_same_as_positive {
                            ext_entries.push_str(" negativeBarColorSameAsPositive=\"1\"");
                        }
                        if !spec.negative_border_same_as_positive {
                            ext_entries.push_str(" negativeBarBorderColorSameAsPositive=\"0\"");
                        }
                        if spec.direction != DataBarDirection::Context {
                            let _ = write!(
                                ext_entries,
                                " direction=\"{}\"",
                                spec.direction.as_ooxml_str()
                            );
                        }
                        if spec.axis_position != DataBarAxisPosition::Automatic {
                            let _ = write!(
                                ext_entries,
                                " axisPosition=\"{}\"",
                                spec.axis_position.as_ooxml_str()
                            );
                        }
                        ext_entries.push('>');
                        write_x14_cfvo(&mut ext_entries, &spec.min_cfvo);
                        write_x14_cfvo(&mut ext_entries, &spec.max_cfvo);
                        if let Some(bc) = spec.border_color {
                            write_color_tag_ns(&mut ext_entries, "x14:borderColor", bc, theme);
                        }
                        if let Some(nfc) = spec.negative_fill_color {
                            write_color_tag_ns(
                                &mut ext_entries,
                                "x14:negativeFillColor",
                                nfc,
                                theme,
                            );
                        }
                        if let Some(nbc) = spec.negative_border_color {
                            write_color_tag_ns(
                                &mut ext_entries,
                                "x14:negativeBorderColor",
                                nbc,
                                theme,
                            );
                        }
                        if let Some(ac) = spec.axis_color {
                            write_color_tag_ns(&mut ext_entries, "x14:axisColor", ac, theme);
                        }
                        let _ = write!(ext_entries,
                            "</x14:dataBar></x14:cfRule><xm:sqref>{}</xm:sqref></x14:conditionalFormatting>",
                            sq
                        );
                    }
                }
                CfRuleKind::IconSet(spec) if block.is_x14_only || rule_needs_x14_only(rule) => {
                    let gid = rule
                        .guid
                        .as_deref()
                        .unwrap_or("{00000000-0000-4000-8000-000000000001}");
                    let sv = if !spec.show_value {
                        " showValue=\"0\""
                    } else {
                        ""
                    };
                    let rev = if spec.reverse { " reverse=\"1\"" } else { "" };
                    let cust = if !spec.custom_icons.is_empty() {
                        " custom=\"1\""
                    } else {
                        ""
                    };
                    ext_entries.push_str(
                        "<x14:conditionalFormatting xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\">",
                    );
                    let _ = write!(ext_entries,
                        "<x14:cfRule type=\"iconSet\" priority=\"{}\" id=\"{}\"><x14:iconSet iconSet=\"{}\"{}{}{}>",
                        rule.priority,
                        xml_escape(gid),
                        spec.set.as_ooxml_str(),
                        sv,
                        rev,
                        cust
                    );
                    for cfvo in &spec.cfvos {
                        write_x14_cfvo(&mut ext_entries, cfvo);
                    }
                    for ci in &spec.custom_icons {
                        let _ = write!(
                            ext_entries,
                            "<x14:cfIcon iconSet=\"{}\" iconId=\"{}\"/>",
                            ci.icon_set.as_ooxml_str(),
                            ci.icon_id.unwrap_or(0)
                        );
                    }
                    let _ = write!(ext_entries,
                        "</x14:iconSet></x14:cfRule><xm:sqref>{}</xm:sqref></x14:conditionalFormatting>",
                        sq
                    );
                }
                _ => {}
            }
        }
    }

    if !ext_entries.is_empty() {
        xml.push_str(
            "<extLst><ext uri=\"{78C0D931-6437-407d-A8EE-F0AAD7539E65}\" \
xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\"><x14:conditionalFormattings>",
        );
        xml.push_str(&ext_entries);
        xml.push_str("</x14:conditionalFormattings></ext></extLst>");
    }
}
