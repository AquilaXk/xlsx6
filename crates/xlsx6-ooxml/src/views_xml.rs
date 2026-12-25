use std::fmt::Write;
use xlsx6_grid::{
    CalcMode, CalcPrSpec, CellAddr, ColorSpec, FreezePane, HeaderFooterSpec, PaneQuadrant,
    PaneSelectionSpec, PaneState, SheetPaneSpec, SheetViewSpec, SheetVisibility, Sqref,
    ThemePalette, WorkbookViewSpec,
};

use crate::styles_xml::{extract_self_or_open_tags, parse_color_attrs_pub, write_color_tag_ns};
use crate::{extract_attr, extract_tag_bodies, xml_escape, xml_unescape};

fn parse_bool_default(val: Option<&str>, default_val: bool) -> bool {
    match val {
        Some(v) => !(v == "0" || v.eq_ignore_ascii_case("false")),
        None => default_val,
    }
}

fn parse_bool_true(val: Option<&str>) -> bool {
    match val {
        Some(v) => v == "1" || v.eq_ignore_ascii_case("true"),
        None => false,
    }
}

pub fn parse_workbook_view_xml(wb_xml: &str) -> WorkbookViewSpec {
    let mut spec = WorkbookViewSpec::default();
    let tag = match extract_self_or_open_tags(wb_xml, "<workbookView")
        .into_iter()
        .next()
    {
        Some(t) => t,
        None => return spec,
    };
    spec.x_window = extract_attr(tag, "xWindow").and_then(|s| s.parse::<i32>().ok());
    spec.y_window = extract_attr(tag, "yWindow").and_then(|s| s.parse::<i32>().ok());
    spec.window_width = extract_attr(tag, "windowWidth").and_then(|s| s.parse::<u32>().ok());
    spec.window_height = extract_attr(tag, "windowHeight").and_then(|s| s.parse::<u32>().ok());
    spec.active_tab = extract_attr(tag, "activeTab")
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    spec.first_sheet = extract_attr(tag, "firstSheet")
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    spec.show_horizontal_scroll =
        parse_bool_default(extract_attr(tag, "showHorizontalScroll"), true);
    spec.show_vertical_scroll = parse_bool_default(extract_attr(tag, "showVerticalScroll"), true);
    spec.show_sheet_tabs = parse_bool_default(extract_attr(tag, "showSheetTabs"), true);
    spec.minimized = parse_bool_true(extract_attr(tag, "minimized"));
    spec.visibility = extract_attr(tag, "visibility")
        .map(SheetVisibility::from_ooxml_str)
        .unwrap_or(SheetVisibility::Visible);
    spec.tab_ratio = extract_attr(tag, "tabRatio").and_then(|s| s.parse::<u16>().ok());
    spec.auto_filter_date_grouping =
        parse_bool_default(extract_attr(tag, "autoFilterDateGrouping"), true);
    spec
}

pub fn write_workbook_view_xml(xml: &mut String, view: &WorkbookViewSpec) {
    xml.push_str("<bookViews><workbookView");
    if let Some(xw) = view.x_window {
        let _ = write!(xml, " xWindow=\"{}\"", xw);
    }
    if let Some(yw) = view.y_window {
        let _ = write!(xml, " yWindow=\"{}\"", yw);
    }
    if let Some(ww) = view.window_width {
        let _ = write!(xml, " windowWidth=\"{}\"", ww);
    }
    if let Some(wh) = view.window_height {
        let _ = write!(xml, " windowHeight=\"{}\"", wh);
    }
    if view.first_sheet > 0 {
        let _ = write!(xml, " firstSheet=\"{}\"", view.first_sheet);
    }
    if view.active_tab > 0 {
        let _ = write!(xml, " activeTab=\"{}\"", view.active_tab);
    }
    if !view.show_horizontal_scroll {
        xml.push_str(" showHorizontalScroll=\"0\"");
    }
    if !view.show_vertical_scroll {
        xml.push_str(" showVerticalScroll=\"0\"");
    }
    if !view.show_sheet_tabs {
        xml.push_str(" showSheetTabs=\"0\"");
    }
    if view.minimized {
        xml.push_str(" minimized=\"1\"");
    }
    if view.visibility != SheetVisibility::Visible {
        let _ = write!(xml, " visibility=\"{}\"", view.visibility.as_ooxml_str());
    }
    if let Some(tr) = view.tab_ratio {
        let _ = write!(xml, " tabRatio=\"{}\"", tr);
    }
    if !view.auto_filter_date_grouping {
        xml.push_str(" autoFilterDateGrouping=\"0\"");
    }
    xml.push_str("/></bookViews>");
}

pub fn parse_calc_pr_xml(wb_xml: &str) -> CalcPrSpec {
    let mut spec = CalcPrSpec::default();
    let tag = match extract_self_or_open_tags(wb_xml, "<calcPr")
        .into_iter()
        .next()
    {
        Some(t) => t,
        None => return spec,
    };
    spec.calc_id = extract_attr(tag, "calcId").and_then(|s| s.parse::<u32>().ok());
    if let Some(cm) = extract_attr(tag, "calcMode") {
        spec.calc_mode = CalcMode::from_ooxml_str(cm);
    }
    spec.full_calc_on_load = parse_bool_true(extract_attr(tag, "fullCalcOnLoad"));
    spec.iterate = parse_bool_true(extract_attr(tag, "iterate"));
    if let Some(ic) = extract_attr(tag, "iterateCount").and_then(|s| s.parse::<u32>().ok()) {
        spec.iterate_count = ic;
    }
    if let Some(id) = extract_attr(tag, "iterateDelta").and_then(|s| s.parse::<f64>().ok()) {
        spec.iterate_delta = id;
    }
    spec.force_full_calc = parse_bool_true(extract_attr(tag, "forceFullCalc"));
    spec
}

pub fn write_calc_pr_xml(xml: &mut String, cp: &CalcPrSpec) {
    xml.push_str("<calcPr");
    if let Some(cid) = cp.calc_id {
        let _ = write!(xml, " calcId=\"{}\"", cid);
    }
    if cp.calc_mode != CalcMode::Auto {
        let _ = write!(xml, " calcMode=\"{}\"", cp.calc_mode.as_ooxml_str());
    }
    if cp.full_calc_on_load {
        xml.push_str(" fullCalcOnLoad=\"1\"");
    }
    if cp.iterate {
        let _ = write!(
            xml,
            " iterate=\"1\" iterateCount=\"{}\" iterateDelta=\"{}\"",
            cp.iterate_count, cp.iterate_delta
        );
    }
    if cp.force_full_calc {
        xml.push_str(" forceFullCalc=\"1\"");
    }
    xml.push_str("/>");
}

pub fn parse_workbook_sheets_with_state(
    wb_xml: &str,
) -> Vec<(String, Option<String>, SheetVisibility)> {
    let mut list = Vec::new();
    let sheets_block = match extract_tag_bodies(wb_xml, "<sheets", "</sheets>")
        .into_iter()
        .next()
    {
        Some(b) => b,
        None => return list,
    };
    for tag in extract_self_or_open_tags(sheets_block, "<sheet") {
        if let Some(raw_name) = extract_attr(tag, "name") {
            let rid = extract_attr(tag, "r:id")
                .or_else(|| extract_attr(tag, "id"))
                .map(|s| s.to_owned());
            let vis = extract_attr(tag, "state")
                .map(SheetVisibility::from_ooxml_str)
                .unwrap_or(SheetVisibility::Visible);
            list.push((xml_unescape(raw_name), rid, vis));
        }
    }
    list
}

pub fn parse_sheet_tab_color(ws_xml: &str) -> Option<ColorSpec> {
    let sp_body = extract_tag_bodies(ws_xml, "<sheetPr", "</sheetPr>")
        .into_iter()
        .next()?;
    let tc_tag = extract_self_or_open_tags(sp_body, "<tabColor")
        .into_iter()
        .next()?;
    let col = parse_color_attrs_pub(tc_tag);
    if col == ColorSpec::Auto {
        None
    } else {
        Some(col)
    }
}

pub fn write_sheet_pr_xml(
    xml: &mut String,
    filter_mode: bool,
    fit_to_page: bool,
    tab_color: Option<ColorSpec>,
    theme: &ThemePalette,
) {
    if !filter_mode && !fit_to_page && tab_color.is_none() {
        return;
    }
    xml.push_str("<sheetPr");
    if filter_mode {
        xml.push_str(" filterMode=\"1\"");
    }
    if !fit_to_page && tab_color.is_none() {
        xml.push_str("/>");
        return;
    }
    xml.push('>');
    if let Some(tc) = tab_color {
        write_color_tag_ns(xml, "tabColor", tc, theme);
    }
    if fit_to_page {
        xml.push_str("<pageSetUpPr fitToPage=\"1\"/>");
    }
    xml.push_str("</sheetPr>");
}

pub fn parse_sheet_view_xml(ws_xml: &str) -> (SheetViewSpec, Option<FreezePane>) {
    let mut spec = SheetViewSpec::default();
    let mut legacy_freeze = None;

    let sv_tag = match extract_self_or_open_tags(ws_xml, "<sheetView")
        .into_iter()
        .next()
    {
        Some(t) => t,
        None => return (spec, None),
    };

    spec.workbook_view_id = extract_attr(sv_tag, "workbookViewId")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    spec.show_grid_lines = parse_bool_default(extract_attr(sv_tag, "showGridLines"), true);
    spec.show_row_col_headers = parse_bool_default(extract_attr(sv_tag, "showRowColHeaders"), true);
    spec.show_zeros = parse_bool_default(extract_attr(sv_tag, "showZeros"), true);
    spec.right_to_left = parse_bool_true(extract_attr(sv_tag, "rightToLeft"));
    spec.tab_selected = parse_bool_true(extract_attr(sv_tag, "tabSelected"));
    spec.zoom_scale = extract_attr(sv_tag, "zoomScale").and_then(|s| s.parse::<u16>().ok());
    spec.zoom_scale_normal =
        extract_attr(sv_tag, "zoomScaleNormal").and_then(|s| s.parse::<u16>().ok());
    spec.top_left_cell =
        extract_attr(sv_tag, "topLeftCell").and_then(|s| CellAddr::from_a1(s).ok());
    spec.default_grid_color = parse_bool_default(extract_attr(sv_tag, "defaultGridColor"), true);
    spec.color_id = extract_attr(sv_tag, "colorId").and_then(|s| s.parse::<u16>().ok());

    if let Some(sv_body) = extract_tag_bodies(ws_xml, "<sheetView", "</sheetView>")
        .into_iter()
        .next()
    {
        if let Some(pane_tag) = extract_self_or_open_tags(sv_body, "<pane")
            .into_iter()
            .next()
        {
            let x_split = extract_attr(pane_tag, "xSplit")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            let y_split = extract_attr(pane_tag, "ySplit")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            let top_left_cell =
                extract_attr(pane_tag, "topLeftCell").and_then(|s| CellAddr::from_a1(s).ok());
            let state = extract_attr(pane_tag, "state")
                .map(PaneState::from_ooxml_str)
                .unwrap_or(PaneState::Split);
            let default_quad = match (x_split > 0.0, y_split > 0.0) {
                (true, true) => PaneQuadrant::BottomRight,
                (false, true) => PaneQuadrant::BottomLeft,
                (true, false) => PaneQuadrant::TopRight,
                (false, false) => PaneQuadrant::TopLeft,
            };
            let active_pane = extract_attr(pane_tag, "activePane")
                .and_then(PaneQuadrant::from_ooxml_str)
                .unwrap_or(default_quad);

            spec.pane = Some(SheetPaneSpec {
                x_split,
                y_split,
                top_left_cell,
                active_pane,
                state,
            });

            if matches!(state, PaneState::Frozen | PaneState::FrozenSplit) {
                let inferred_tlc = top_left_cell.unwrap_or_else(|| CellAddr {
                    row: (y_split.round() as u32).saturating_add(1).max(1),
                    col: (x_split.round() as u16).saturating_add(1).max(1),
                });
                legacy_freeze = Some(FreezePane {
                    top_left_cell: inferred_tlc,
                    x_split: x_split.round() as u16,
                    y_split: y_split.round() as u32,
                });
            }
        }

        for sel_tag in extract_self_or_open_tags(sv_body, "<selection") {
            let pane = extract_attr(sel_tag, "pane").and_then(PaneQuadrant::from_ooxml_str);
            let active_cell =
                extract_attr(sel_tag, "activeCell").and_then(|s| CellAddr::from_a1(s).ok());
            let sqref = extract_attr(sel_tag, "sqref").and_then(|s| Sqref::from_sqref_str(s).ok());
            if pane.is_some() || active_cell.is_some() || sqref.is_some() {
                spec.selections.push(PaneSelectionSpec {
                    pane,
                    active_cell,
                    sqref,
                });
            }
        }
    }

    (spec, legacy_freeze)
}

fn fmt_split_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}

pub fn write_sheet_view_xml(
    xml: &mut String,
    sv: &SheetViewSpec,
    show_grid_lines: bool,
    legacy_freeze: Option<FreezePane>,
    is_selected_fallback: bool,
) {
    xml.push_str("<sheetViews><sheetView");
    if sv.tab_selected || is_selected_fallback {
        xml.push_str(" tabSelected=\"1\"");
    }
    if !show_grid_lines {
        xml.push_str(" showGridLines=\"0\"");
    } else {
        xml.push_str(" showGridLines=\"1\"");
    }
    if !sv.show_row_col_headers {
        xml.push_str(" showRowColHeaders=\"0\"");
    }
    if !sv.show_zeros {
        xml.push_str(" showZeros=\"0\"");
    }
    if sv.right_to_left {
        xml.push_str(" rightToLeft=\"1\"");
    }
    if !sv.default_grid_color {
        xml.push_str(" defaultGridColor=\"0\"");
    }
    if let Some(cid) = sv.color_id {
        let _ = write!(xml, " colorId=\"{}\"", cid);
    }
    if let Some(tlc) = sv.top_left_cell {
        let _ = write!(xml, " topLeftCell=\"{}\"", tlc.to_a1());
    }
    if let Some(zs) = sv.zoom_scale {
        let _ = write!(xml, " zoomScale=\"{}\"", zs);
    }
    if let Some(zsn) = sv.zoom_scale_normal {
        let _ = write!(xml, " zoomScaleNormal=\"{}\"", zsn);
    }
    let _ = write!(xml, " workbookViewId=\"{}\"", sv.workbook_view_id);

    let effective_pane = sv.pane.or_else(|| {
        legacy_freeze.map(|fp| {
            let active_pane = match (fp.x_split > 0, fp.y_split > 0) {
                (true, true) => PaneQuadrant::BottomRight,
                (false, true) => PaneQuadrant::BottomLeft,
                (true, false) => PaneQuadrant::TopRight,
                (false, false) => PaneQuadrant::TopLeft,
            };
            SheetPaneSpec {
                x_split: fp.x_split as f64,
                y_split: fp.y_split as f64,
                top_left_cell: Some(fp.top_left_cell),
                active_pane,
                state: PaneState::Frozen,
            }
        })
    });

    if effective_pane.is_none() && sv.selections.is_empty() {
        xml.push_str("/></sheetViews>");
        return;
    }

    xml.push('>');
    if let Some(pane) = effective_pane {
        xml.push_str("<pane");
        if pane.x_split > 0.0 {
            let _ = write!(xml, " xSplit=\"{}\"", fmt_split_number(pane.x_split));
        }
        if pane.y_split > 0.0 {
            let _ = write!(xml, " ySplit=\"{}\"", fmt_split_number(pane.y_split));
        }
        if let Some(tlc) = pane.top_left_cell {
            let _ = write!(xml, " topLeftCell=\"{}\"", tlc.to_a1());
        }
        let _ = write!(
            xml,
            " activePane=\"{}\" state=\"{}\"/>",
            pane.active_pane.as_ooxml_str(),
            pane.state.as_ooxml_str()
        );
    }
    for sel in &sv.selections {
        xml.push_str("<selection");
        if let Some(p) = sel.pane {
            let _ = write!(xml, " pane=\"{}\"", p.as_ooxml_str());
        }
        if let Some(ac) = sel.active_cell {
            let _ = write!(xml, " activeCell=\"{}\"", ac.to_a1());
        }
        if let Some(ref sq) = sel.sqref {
            let _ = write!(xml, " sqref=\"{}\"", xml_escape(&sq.to_sqref_string()));
        }
        xml.push_str("/>");
    }
    xml.push_str("</sheetView></sheetViews>");
}

pub fn parse_header_footer_xml(ws_xml: &str) -> Option<HeaderFooterSpec> {
    let hf_tag = extract_self_or_open_tags(ws_xml, "<headerFooter")
        .into_iter()
        .next()?;
    let hf_body = extract_tag_bodies(ws_xml, "<headerFooter", "</headerFooter>")
        .into_iter()
        .next()
        .unwrap_or("");
    let spec = HeaderFooterSpec {
        different_odd_even: parse_bool_true(extract_attr(hf_tag, "differentOddEven")),
        different_first: parse_bool_true(extract_attr(hf_tag, "differentFirst")),
        odd_header: extract_tag_bodies(hf_body, "<oddHeader", "</oddHeader>")
            .into_iter()
            .next()
            .map(xml_unescape),
        odd_footer: extract_tag_bodies(hf_body, "<oddFooter", "</oddFooter>")
            .into_iter()
            .next()
            .map(xml_unescape),
        even_header: extract_tag_bodies(hf_body, "<evenHeader", "</evenHeader>")
            .into_iter()
            .next()
            .map(xml_unescape),
        even_footer: extract_tag_bodies(hf_body, "<evenFooter", "</evenFooter>")
            .into_iter()
            .next()
            .map(xml_unescape),
        first_header: extract_tag_bodies(hf_body, "<firstHeader", "</firstHeader>")
            .into_iter()
            .next()
            .map(xml_unescape),
        first_footer: extract_tag_bodies(hf_body, "<firstFooter", "</firstFooter>")
            .into_iter()
            .next()
            .map(xml_unescape),
    };
    if spec.is_empty() {
        None
    } else {
        Some(spec)
    }
}

pub fn write_header_footer_xml(xml: &mut String, hf: &HeaderFooterSpec) {
    if hf.is_empty() {
        return;
    }
    xml.push_str("<headerFooter");
    if hf.different_odd_even {
        xml.push_str(" differentOddEven=\"1\"");
    }
    if hf.different_first {
        xml.push_str(" differentFirst=\"1\"");
    }
    xml.push('>');
    for (tag, val_opt) in [
        ("oddHeader", &hf.odd_header),
        ("oddFooter", &hf.odd_footer),
        ("evenHeader", &hf.even_header),
        ("evenFooter", &hf.even_footer),
        ("firstHeader", &hf.first_header),
        ("firstFooter", &hf.first_footer),
    ] {
        if let Some(val) = val_opt {
            let _ = write!(xml, "<{}>{}</{}>", tag, xml_escape(val), tag);
        }
    }
    xml.push_str("</headerFooter>");
}
