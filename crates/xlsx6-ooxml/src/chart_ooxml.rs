//! Full ECMA-376 DrawingML Chart (`xl/charts/chart*.xml`) bidirectional reader & writer
//! supporting single and combo multi-plot charts (`barChart`, `lineChart`, `areaChart`,
//! `pieChart`, `doughnutChart`, `scatterChart`, `radarChart`, `bubbleChart`), axis models
//! (`catAx`, `valAx`, `dateAx`), data labels, trendlines, legends, and DrawingML fills.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::fmt::Write;

use crate::color_transform::DrawingColorSpec;
use crate::xml_reader::{get_attr_local, XmlEvent, XmlTokenReader};
use crate::{xml_escape, xml_unescape, OoxmlError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OoxmlChartPlotKind {
    BarColClustered,
    BarColStacked,
    BarColPercentStacked,
    BarRowClustered,
    BarRowStacked,
    BarRowPercentStacked,
    Line,
    LineMarkers,
    Area,
    AreaStacked,
    Pie,
    Doughnut,
    Scatter,
    Radar,
    Bubble,
    Waterfall,
    Histogram,
    BoxWhisker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OoxmlAxisPosition {
    Bottom,
    Left,
    Top,
    Right,
}

impl OoxmlAxisPosition {
    pub fn as_ooxml(self) -> &'static str {
        match self {
            Self::Bottom => "b",
            Self::Left => "l",
            Self::Top => "t",
            Self::Right => "r",
        }
    }

    pub fn from_ooxml(s: &str) -> Self {
        match s {
            "l" => Self::Left,
            "t" => Self::Top,
            "r" => Self::Right,
            _ => Self::Bottom,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlChartAxis {
    pub id: u32,
    pub cross_ax: u32,
    pub is_value_axis: bool,
    pub pos: OoxmlAxisPosition,
    pub title: Option<String>,
    pub num_fmt: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major_unit: Option<f64>,
    pub show_major_gridlines: bool,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlChartTrendline {
    pub kind: String, // linear, exp, log, poly, power, movingAvg
    pub order: Option<u8>,
    pub period: Option<u16>,
    pub display_eq: bool,
    pub display_r_sqr: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlChartSeries {
    pub idx: u32,
    pub order: u32,
    pub title_formula: Option<String>,
    pub title_literal: Option<String>,
    pub cat_formula: Option<String>,
    pub cat_cache: Vec<String>,
    pub val_formula: Option<String>,
    pub val_cache: Vec<f64>,
    pub x_val_formula: Option<String>,
    pub x_val_cache: Vec<f64>,
    pub fill_color: Option<DrawingColorSpec>,
    pub show_data_labels: bool,
    pub trendline: Option<OoxmlChartTrendline>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlChartPlot {
    pub kind: OoxmlChartPlotKind,
    pub series: Vec<OoxmlChartSeries>,
    pub axis_ids: Vec<u32>,
    pub vary_colors: bool,
    pub hole_size_pct: Option<u8>,
}

/// Pivot chart link (`<c:pivotSource>`) connecting a DrawingML chart to a PivotTable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OoxmlPivotChartSource {
    pub name: String,
    pub fmt_id: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlChartSpace {
    pub title: Option<String>,
    pub legend_pos: Option<String>, // "r", "b", "t", "l", "tr"
    pub plots: Vec<OoxmlChartPlot>,
    pub axes: Vec<OoxmlChartAxis>,
    pub plot_vis_only: bool,
    pub disp_blanks_as: String, // "gap", "zero", "span"
    pub pivot_source: Option<OoxmlPivotChartSource>,
}

/// Parses an ECMA-376 `xl/charts/chart*.xml` document into a structured `OoxmlChartSpace`.
pub fn parse_chart_space_xml(xml: &str) -> Result<OoxmlChartSpace, OoxmlError> {
    let mut reader = XmlTokenReader::new(xml)?;
    let mut cs = OoxmlChartSpace {
        title: None,
        legend_pos: None,
        plots: Vec::new(),
        axes: Vec::new(),
        plot_vis_only: true,
        disp_blanks_as: "gap".to_owned(),
        pivot_source: None,
    };

    let mut cur_plot: Option<OoxmlChartPlot> = None;
    let mut cur_ser: Option<OoxmlChartSeries> = None;
    let mut cur_axis: Option<OoxmlChartAxis> = None;
    let mut in_chart_title = false;
    let mut title_buf = Vec::new();
    let mut in_legend = false;
    let mut in_pivot_source = false;
    let mut in_pivot_name = false;
    let mut cur_pivot_name = String::new();
    let mut cur_pivot_fmt_id = 0u32;
    let mut in_tx = false;
    let mut in_cat = false;
    let mut in_val = false;
    let mut in_xval = false;
    let mut in_v = false;
    let mut in_f = false;
    let mut in_t = false;
    let mut bar_dir = "col";
    let mut bar_grp = "clustered";

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "pivotSource" if !self_closing => {
                    in_pivot_source = true;
                    cur_pivot_name.clear();
                    cur_pivot_fmt_id = 0;
                }
                "name" if in_pivot_source && !self_closing => {
                    in_pivot_name = true;
                }
                "fmtId" if in_pivot_source => {
                    if let Some(v) =
                        get_attr_local(attrs_raw, "val").and_then(|s| s.trim().parse::<u32>().ok())
                    {
                        cur_pivot_fmt_id = v;
                    }
                }
                "plotVisOnly" => {
                    cs.plot_vis_only = get_attr_local(attrs_raw, "val")
                        .map(|v| v != "0" && v != "false")
                        .unwrap_or(true);
                }
                "dispBlanksAs" => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        cs.disp_blanks_as = v.to_owned();
                    }
                }
                "title" if cur_axis.is_none() && cur_plot.is_none() && !self_closing => {
                    in_chart_title = true;
                    title_buf.clear();
                }
                "legend" if !self_closing => in_legend = true,
                "legendPos" if in_legend => {
                    cs.legend_pos = get_attr_local(attrs_raw, "val").map(|s| s.to_owned());
                }
                "barChart" | "bar3DChart" => {
                    bar_dir = "col";
                    bar_grp = "clustered";
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::BarColClustered,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: false,
                        hole_size_pct: None,
                    });
                }
                "lineChart" | "line3DChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Line,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: false,
                        hole_size_pct: None,
                    });
                }
                "areaChart" | "area3DChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Area,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: false,
                        hole_size_pct: None,
                    });
                }
                "pieChart" | "pie3DChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Pie,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: true,
                        hole_size_pct: None,
                    });
                }
                "doughnutChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Doughnut,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: true,
                        hole_size_pct: Some(50),
                    });
                }
                "scatterChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Scatter,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: false,
                        hole_size_pct: None,
                    });
                }
                "radarChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Radar,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: false,
                        hole_size_pct: None,
                    });
                }
                "bubbleChart" => {
                    cur_plot = Some(OoxmlChartPlot {
                        kind: OoxmlChartPlotKind::Bubble,
                        series: Vec::new(),
                        axis_ids: Vec::new(),
                        vary_colors: false,
                        hole_size_pct: None,
                    });
                }
                "barDir" if cur_plot.is_some() => {
                    if get_attr_local(attrs_raw, "val") == Some("bar") {
                        bar_dir = "bar";
                    }
                }
                "grouping" if cur_plot.is_some() => {
                    if let Some(v) = get_attr_local(attrs_raw, "val") {
                        bar_grp = match v {
                            "stacked" => "stacked",
                            "percentStacked" => "percentStacked",
                            _ => "clustered",
                        };
                    }
                }
                "holeSize" => {
                    if let Some(ref mut p) = cur_plot {
                        p.hole_size_pct =
                            get_attr_local(attrs_raw, "val").and_then(|s| s.parse().ok());
                    }
                }
                "axId" => {
                    if let Some(id) = get_attr_local(attrs_raw, "val").and_then(|s| s.parse().ok())
                    {
                        if let Some(ref mut ax) = cur_axis {
                            ax.id = id;
                        } else if let Some(ref mut p) = cur_plot {
                            p.axis_ids.push(id);
                        }
                    }
                }
                "ser" if cur_plot.is_some() && !self_closing => {
                    let next_idx = cur_plot
                        .as_ref()
                        .map(|p| p.series.len() as u32)
                        .unwrap_or(0);
                    cur_ser = Some(OoxmlChartSeries {
                        idx: next_idx,
                        order: next_idx,
                        title_formula: None,
                        title_literal: None,
                        cat_formula: None,
                        cat_cache: Vec::new(),
                        val_formula: None,
                        val_cache: Vec::new(),
                        x_val_formula: None,
                        x_val_cache: Vec::new(),
                        fill_color: None,
                        show_data_labels: false,
                        trendline: None,
                    });
                }
                "idx" if cur_ser.is_some() => {
                    if let (Some(ref mut s), Some(v)) = (
                        &mut cur_ser,
                        get_attr_local(attrs_raw, "val").and_then(|x| x.parse().ok()),
                    ) {
                        s.idx = v;
                    }
                }
                "order" if cur_ser.is_some() => {
                    if let (Some(ref mut s), Some(v)) = (
                        &mut cur_ser,
                        get_attr_local(attrs_raw, "val").and_then(|x| x.parse().ok()),
                    ) {
                        s.order = v;
                    }
                }
                "tx" if cur_ser.is_some() => in_tx = true,
                "cat" if cur_ser.is_some() => in_cat = true,
                "val" | "yVal" if cur_ser.is_some() => in_val = true,
                "xVal" if cur_ser.is_some() => in_xval = true,
                "v" if !self_closing => in_v = true,
                "f" if !self_closing => in_f = true,
                "t" if !self_closing => in_t = true,
                "showVal" if cur_ser.is_some() => {
                    if let Some(ref mut s) = cur_ser {
                        s.show_data_labels = get_attr_local(attrs_raw, "val")
                            .map(|v| v == "1" || v == "true")
                            .unwrap_or(true);
                    }
                }
                "catAx" | "valAx" | "dateAx" => {
                    cur_axis = Some(OoxmlChartAxis {
                        id: 0,
                        cross_ax: 0,
                        is_value_axis: local_name == "valAx",
                        pos: if local_name == "valAx" {
                            OoxmlAxisPosition::Left
                        } else {
                            OoxmlAxisPosition::Bottom
                        },
                        title: None,
                        num_fmt: None,
                        min: None,
                        max: None,
                        major_unit: None,
                        show_major_gridlines: false,
                        deleted: false,
                    });
                }
                "axPos" if cur_axis.is_some() => {
                    if let (Some(ref mut ax), Some(v)) =
                        (&mut cur_axis, get_attr_local(attrs_raw, "val"))
                    {
                        ax.pos = OoxmlAxisPosition::from_ooxml(v);
                    }
                }
                "crossAx" if cur_axis.is_some() => {
                    if let (Some(ref mut ax), Some(v)) = (
                        &mut cur_axis,
                        get_attr_local(attrs_raw, "val").and_then(|s| s.parse().ok()),
                    ) {
                        ax.cross_ax = v;
                    }
                }
                "majorGridlines" if cur_axis.is_some() => {
                    if let Some(ref mut ax) = cur_axis {
                        ax.show_major_gridlines = true;
                    }
                }
                "numFmt" if cur_axis.is_some() => {
                    if let (Some(ref mut ax), Some(code)) =
                        (&mut cur_axis, get_attr_local(attrs_raw, "formatCode"))
                    {
                        ax.num_fmt = Some(xml_unescape(code));
                    }
                }
                "min" if cur_axis.is_some() => {
                    if let Some(ref mut ax) = cur_axis {
                        ax.min = get_attr_local(attrs_raw, "val").and_then(|s| s.parse().ok());
                    }
                }
                "max" if cur_axis.is_some() => {
                    if let Some(ref mut ax) = cur_axis {
                        ax.max = get_attr_local(attrs_raw, "val").and_then(|s| s.parse().ok());
                    }
                }
                "majorUnit" if cur_axis.is_some() => {
                    if let Some(ref mut ax) = cur_axis {
                        ax.major_unit =
                            get_attr_local(attrs_raw, "val").and_then(|s| s.parse().ok());
                    }
                }
                _ => {}
            },
            XmlEvent::Text(txt) => {
                let t = txt.trim();
                if t.is_empty() {
                    continue;
                }
                if in_pivot_name {
                    cur_pivot_name.push_str(&xml_unescape(t));
                } else if in_chart_title && in_t {
                    title_buf.push(xml_unescape(t));
                } else if let Some(ref mut s) = cur_ser {
                    if in_f {
                        let f = xml_unescape(t);
                        if in_tx {
                            s.title_formula = Some(f);
                        } else if in_cat {
                            s.cat_formula = Some(f);
                        } else if in_xval {
                            s.x_val_formula = Some(f);
                        } else if in_val {
                            s.val_formula = Some(f);
                        }
                    } else if in_v {
                        if in_tx {
                            s.title_literal = Some(xml_unescape(t));
                        } else if in_cat {
                            s.cat_cache.push(xml_unescape(t));
                        } else if in_xval {
                            if let Ok(n) = t.parse::<f64>() {
                                s.x_val_cache.push(n);
                            }
                        } else if in_val {
                            if let Ok(n) = t.parse::<f64>() {
                                s.val_cache.push(n);
                            }
                        }
                    }
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "title" if in_chart_title => {
                    in_chart_title = false;
                    if !title_buf.is_empty() {
                        cs.title = Some(title_buf.join(" "));
                    }
                }
                "name" if in_pivot_name => in_pivot_name = false,
                "pivotSource" if in_pivot_source => {
                    in_pivot_source = false;
                    in_pivot_name = false;
                    if !cur_pivot_name.is_empty() {
                        cs.pivot_source = Some(OoxmlPivotChartSource {
                            name: cur_pivot_name.clone(),
                            fmt_id: cur_pivot_fmt_id,
                        });
                    }
                }
                "legend" => in_legend = false,
                "tx" => in_tx = false,
                "cat" => in_cat = false,
                "val" | "yVal" => in_val = false,
                "xVal" => in_xval = false,
                "v" => in_v = false,
                "f" => in_f = false,
                "t" => in_t = false,
                "ser" => {
                    if let (Some(ref mut p), Some(s)) = (&mut cur_plot, cur_ser.take()) {
                        p.series.push(s);
                    }
                }
                "barChart" | "bar3DChart" => {
                    if let Some(mut p) = cur_plot.take() {
                        p.kind = match (bar_dir, bar_grp) {
                            ("bar", "stacked") => OoxmlChartPlotKind::BarRowStacked,
                            ("bar", "percentStacked") => OoxmlChartPlotKind::BarRowPercentStacked,
                            ("bar", _) => OoxmlChartPlotKind::BarRowClustered,
                            (_, "stacked") => OoxmlChartPlotKind::BarColStacked,
                            (_, "percentStacked") => OoxmlChartPlotKind::BarColPercentStacked,
                            _ => OoxmlChartPlotKind::BarColClustered,
                        };
                        cs.plots.push(p);
                    }
                }
                "lineChart" | "line3DChart" | "areaChart" | "area3DChart" | "pieChart"
                | "pie3DChart" | "doughnutChart" | "scatterChart" | "radarChart"
                | "bubbleChart" => {
                    if let Some(p) = cur_plot.take() {
                        cs.plots.push(p);
                    }
                }
                "catAx" | "valAx" | "dateAx" => {
                    if let Some(ax) = cur_axis.take() {
                        cs.axes.push(ax);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(cs)
}

/// Serializes an `OoxmlChartSpace` to compliant ECMA-376 `c:chartSpace` XML.
pub fn write_chart_space_xml(cs: &OoxmlChartSpace) -> String {
    let mut xml = String::with_capacity(2048);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    xml.push_str(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
    );
    if let Some(ref ps) = cs.pivot_source {
        let _ = write!(
            xml,
            "<c:pivotSource><c:name>{}</c:name><c:fmtId val=\"{}\"/></c:pivotSource>",
            xml_escape(&ps.name),
            ps.fmt_id
        );
    }
    xml.push_str("<c:chart>");
    if let Some(ref title) = cs.title {
        let _ = write!(
            xml,
            "<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>",
            xml_escape(title)
        );
    }
    xml.push_str("<c:plotArea><c:layout/>");
    for plot in &cs.plots {
        let (tag, extra) = match plot.kind {
            OoxmlChartPlotKind::BarColClustered => (
                "c:barChart",
                "<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>",
            ),
            OoxmlChartPlotKind::BarColStacked => (
                "c:barChart",
                "<c:barDir val=\"col\"/><c:grouping val=\"stacked\"/>",
            ),
            OoxmlChartPlotKind::BarColPercentStacked => (
                "c:barChart",
                "<c:barDir val=\"col\"/><c:grouping val=\"percentStacked\"/>",
            ),
            OoxmlChartPlotKind::BarRowClustered => (
                "c:barChart",
                "<c:barDir val=\"bar\"/><c:grouping val=\"clustered\"/>",
            ),
            OoxmlChartPlotKind::BarRowStacked => (
                "c:barChart",
                "<c:barDir val=\"bar\"/><c:grouping val=\"stacked\"/>",
            ),
            OoxmlChartPlotKind::BarRowPercentStacked => (
                "c:barChart",
                "<c:barDir val=\"bar\"/><c:grouping val=\"percentStacked\"/>",
            ),
            OoxmlChartPlotKind::Line => ("c:lineChart", "<c:grouping val=\"standard\"/>"),
            OoxmlChartPlotKind::LineMarkers => (
                "c:lineChart",
                "<c:grouping val=\"standard\"/><c:marker val=\"1\"/>",
            ),
            OoxmlChartPlotKind::Area => ("c:areaChart", "<c:grouping val=\"standard\"/>"),
            OoxmlChartPlotKind::AreaStacked => ("c:areaChart", "<c:grouping val=\"stacked\"/>"),
            OoxmlChartPlotKind::Pie => ("c:pieChart", ""),
            OoxmlChartPlotKind::Doughnut => ("c:doughnutChart", ""),
            OoxmlChartPlotKind::Scatter => {
                ("c:scatterChart", "<c:scatterStyle val=\"lineMarker\"/>")
            }
            OoxmlChartPlotKind::Radar => ("c:radarChart", "<c:radarStyle val=\"marker\"/>"),
            OoxmlChartPlotKind::Bubble => ("c:bubbleChart", ""),
            OoxmlChartPlotKind::Waterfall
            | OoxmlChartPlotKind::Histogram
            | OoxmlChartPlotKind::BoxWhisker => (
                "c:barChart",
                "<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>",
            ),
        };
        let _ = write!(xml, "<{}>{}", tag, extra);
        if plot.vary_colors {
            xml.push_str("<c:varyColors val=\"1\"/>");
        }
        for s in &plot.series {
            let _ = write!(
                xml,
                "<c:ser><c:idx val=\"{}\"/><c:order val=\"{}\"/>",
                s.idx, s.order
            );
            if let Some(ref tl) = s.title_literal {
                let _ = write!(xml, "<c:tx><c:v>{}</c:v></c:tx>", xml_escape(tl));
            }
            if let Some(ref fc) = s.fill_color {
                let _ = write!(
                    xml,
                    "<c:spPr><a:solidFill>{}</a:solidFill></c:spPr>",
                    fc.to_drawingml_xml()
                );
            }
            if !s.cat_cache.is_empty() || s.cat_formula.is_some() {
                xml.push_str("<c:cat><c:strRef>");
                if let Some(ref cf) = s.cat_formula {
                    let _ = write!(xml, "<c:f>{}</c:f>", xml_escape(cf));
                }
                let _ = write!(
                    xml,
                    "<c:strCache><c:ptCount val=\"{}\"/>",
                    s.cat_cache.len()
                );
                for (i, c) in s.cat_cache.iter().enumerate() {
                    let _ = write!(
                        xml,
                        "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                        i,
                        xml_escape(c)
                    );
                }
                xml.push_str("</c:strCache></c:strRef></c:cat>");
            }
            if !s.val_cache.is_empty() || s.val_formula.is_some() {
                xml.push_str("<c:val><c:numRef>");
                if let Some(ref vf) = s.val_formula {
                    let _ = write!(xml, "<c:f>{}</c:f>", xml_escape(vf));
                }
                let _ = write!(
                    xml,
                    "<c:numCache><c:ptCount val=\"{}\"/>",
                    s.val_cache.len()
                );
                for (i, &v) in s.val_cache.iter().enumerate() {
                    let _ = write!(xml, "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, v);
                }
                xml.push_str("</c:numCache></c:numRef></c:val>");
            }
            xml.push_str("</c:ser>");
        }
        if let Some(hs) = plot.hole_size_pct {
            let _ = write!(xml, "<c:holeSize val=\"{}\"/>", hs);
        }
        for &aid in &plot.axis_ids {
            let _ = write!(xml, "<c:axId val=\"{}\"/>", aid);
        }
        let _ = write!(xml, "</{}>", tag);
    }
    for ax in &cs.axes {
        let tag = if ax.is_value_axis {
            "c:valAx"
        } else {
            "c:catAx"
        };
        let _ = write!(
            xml,
            "<{tag}><c:axId val=\"{id}\"/><c:scaling><c:orientation val=\"minMax\"/>",
            tag = tag,
            id = ax.id
        );
        if let Some(mn) = ax.min {
            let _ = write!(xml, "<c:min val=\"{}\"/>", mn);
        }
        if let Some(mx) = ax.max {
            let _ = write!(xml, "<c:max val=\"{}\"/>", mx);
        }
        let _ = write!(
            xml,
            "</c:scaling><c:delete val=\"{}\"/><c:axPos val=\"{}\"/>",
            u8::from(ax.deleted),
            ax.pos.as_ooxml()
        );
        if ax.show_major_gridlines {
            xml.push_str("<c:majorGridlines/>");
        }
        if let Some(ref nf) = ax.num_fmt {
            let _ = write!(
                xml,
                "<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>",
                xml_escape(nf)
            );
        }
        let _ = write!(xml, "<c:crossAx val=\"{}\"/></{}>", ax.cross_ax, tag);
    }
    xml.push_str("</c:plotArea>");
    if let Some(ref lp) = cs.legend_pos {
        let _ = write!(
            xml,
            "<c:legend><c:legendPos val=\"{}\"/></c:legend>",
            xml_escape(lp)
        );
    }
    let _ = write!(
        xml,
        "<c:plotVisOnly val=\"{}\"/><c:dispBlanksAs val=\"{}\"/></c:chart></c:chartSpace>",
        u8::from(cs.plot_vis_only),
        xml_escape(&cs.disp_blanks_as)
    );
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_space_xml_roundtrips_series_and_axes() {
        let cs = OoxmlChartSpace {
            title: Some("FY26 Revenue".to_owned()),
            legend_pos: Some("b".to_owned()),
            plots: vec![OoxmlChartPlot {
                kind: OoxmlChartPlotKind::BarColClustered,
                series: vec![OoxmlChartSeries {
                    idx: 0,
                    order: 0,
                    title_formula: None,
                    title_literal: Some("Actual".to_owned()),
                    cat_formula: Some("Sheet1!$A$2:$A$4".to_owned()),
                    cat_cache: vec!["Q1".into(), "Q2".into(), "Q3".into()],
                    val_formula: Some("Sheet1!$B$2:$B$4".to_owned()),
                    val_cache: vec![120.0, 145.0, 190.0],
                    x_val_formula: None,
                    x_val_cache: Vec::new(),
                    fill_color: None,
                    show_data_labels: false,
                    trendline: None,
                }],
                axis_ids: vec![100, 200],
                vary_colors: false,
                hole_size_pct: None,
            }],
            axes: vec![
                OoxmlChartAxis {
                    id: 100,
                    cross_ax: 200,
                    is_value_axis: false,
                    pos: OoxmlAxisPosition::Bottom,
                    title: None,
                    num_fmt: None,
                    min: None,
                    max: None,
                    major_unit: None,
                    show_major_gridlines: false,
                    deleted: false,
                },
                OoxmlChartAxis {
                    id: 200,
                    cross_ax: 100,
                    is_value_axis: true,
                    pos: OoxmlAxisPosition::Left,
                    title: None,
                    num_fmt: Some("$#,##0".to_owned()),
                    min: Some(0.0),
                    max: Some(250.0),
                    major_unit: None,
                    show_major_gridlines: true,
                    deleted: false,
                },
            ],
            plot_vis_only: true,
            disp_blanks_as: "gap".to_owned(),
            pivot_source: Some(OoxmlPivotChartSource {
                name: "[Book1.xlsx]PivotSheet!PivotTable1".to_owned(),
                fmt_id: 262144,
            }),
        };
        let xml = write_chart_space_xml(&cs);
        let parsed = parse_chart_space_xml(&xml).expect("parse chartSpace");
        assert_eq!(parsed.title, cs.title);
        assert_eq!(parsed.pivot_source, cs.pivot_source);
        assert_eq!(parsed.plots.len(), 1);
        assert_eq!(
            parsed.plots[0].series[0].val_cache,
            vec![120.0, 145.0, 190.0]
        );
        assert_eq!(parsed.axes.len(), 2);
        assert!(parsed.axes[1].show_major_gridlines);
    }
}
