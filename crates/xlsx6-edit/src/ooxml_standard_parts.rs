use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use xlsx6_formula::quote_sheet_name;
use xlsx6_grid::{
    CellAddr, CellRect, CellValue, SheetId, SheetKind, SparseSheet, Sqref, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};
use xlsx6_ooxml::{
    get_attr_local, parse_chart_space_xml, parse_pivot_cache_def_xml, parse_pivot_table_xml,
    write_chart_space_xml, write_pivot_cache_def_xml, write_pivot_table_xml, xml_escape,
    xml_unescape, OoxmlAxisPosition, OoxmlChartAxis, OoxmlChartPlot, OoxmlChartSeries,
    OoxmlChartSpace, OoxmlChartTrendline, OoxmlPivotCacheDef, OoxmlPivotCacheField,
    OoxmlPivotDataField, OoxmlPivotField, OoxmlPivotTableDef, PivotAxisKind, PivotSubtotalKind,
    XmlEvent, XmlTokenReader,
};

use crate::editor_meta::EditorMetadata;
use crate::goal_seek_stats::{ScenarioCellEntry, ScenarioSpec};
use crate::outline_print::{SheetOutlineSpec, SheetPrintLayoutSpec};
use crate::pivot_engine::{
    PivotAxisField, PivotLayoutForm, PivotSlicerSpec, PivotSource, PivotSummaryFn, PivotTableSpec,
    PivotValueField,
};
use crate::sparklines_charts::{
    serialize_sparkline_groups_ooxml, AxisScaleKind, ChartAxisSpec, ChartKind, ChartSeriesSpec,
    ChartSpec, LegendPlacement, SparklineEmptyMode, SparklineGroupSpec, SparklineItemSpec,
    SparklineKind, SparklinePalette, TrendlineKind,
};

const MAX_XML_DEPTH: usize = 64;
const MAX_SCENARIOS_PER_SHEET: usize = 512;
const MAX_SCENARIO_INPUT_CELLS: usize = 1_024;
const MAX_IGNORED_ERRORS_PER_SHEET: usize = 4_096;
const MAX_WATCH_ENTRIES: usize = 1_024;
const MAX_SPARKLINE_GROUPS: usize = 512;
const MAX_SPARKLINES_PER_GROUP: usize = 4_096;
const MAX_MANUAL_BREAKS: usize = 4_096;
const MAX_SLICERS: usize = 256;

const SPARKLINE_EXT_URI: &str = "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}";
const WATCH_WINDOW_EXT_URI: &str = "{F0F6A8A0-3D5C-4D37-9B61-1F86F873A2B1}";

/// Standard ECMA-376 `<ignoredError>` rule record attached to one or more cell ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredErrorEntry {
    pub sqref: Sqref,
    pub eval_error: bool,
    pub two_digit_text_year: bool,
    pub number_stored_as_text: bool,
    pub formula: bool,
    pub formula_range: bool,
    pub unlocked_formula: bool,
    pub empty_cell_reference: bool,
    pub list_data_validation: bool,
    pub calculated_column: bool,
}

impl IgnoredErrorEntry {
    /// Creates an `IgnoredErrorEntry` targeting `sqref` with all flags cleared.
    pub fn new(sqref: Sqref) -> Self {
        Self {
            sqref,
            eval_error: false,
            two_digit_text_year: false,
            number_stored_as_text: false,
            formula: false,
            formula_range: false,
            unlocked_formula: false,
            empty_cell_reference: false,
            list_data_validation: false,
            calculated_column: false,
        }
    }

    /// Returns `true` if at least one error-ignore flag is active.
    pub fn has_any_flag(&self) -> bool {
        self.eval_error
            || self.two_digit_text_year
            || self.number_stored_as_text
            || self.formula
            || self.formula_range
            || self.unlocked_formula
            || self.empty_cell_reference
            || self.list_data_validation
            || self.calculated_column
    }
}

/// Workbook-level Watch Window cell target serialized inside `xl/workbook.xml` `<extLst>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchWindowEntry {
    pub sheet_name: String,
    pub addr: CellAddr,
}

/// Metadata for a standard ECMA-376 What-If data table (`<f t="dataTable" .../>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataTableFormulaSpec {
    pub ref_range: CellRect,
    pub dt2d: bool,
    pub dtr: bool,
    pub r1: Option<CellAddr>,
    pub r2: Option<CellAddr>,
}

fn format_sqref(sqref: &Sqref) -> String {
    sqref
        .0
        .iter()
        .map(|r| {
            if r.min_row == r.max_row && r.min_col == r.max_col {
                CellAddr {
                    row: r.min_row,
                    col: r.min_col,
                }
                .to_a1()
            } else {
                r.to_a1_range()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_sqref(raw: &str) -> Sqref {
    let mut rects = Vec::new();
    for tok in raw.split_whitespace() {
        if tok.contains(':') {
            if let Ok(r) = CellRect::from_a1_range(tok) {
                rects.push(r);
            }
        } else if let Ok(a) = CellAddr::from_a1(tok) {
            rects.push(CellRect::single(a));
        }
    }
    Sqref(rects)
}

fn parse_bool_attr(attrs_raw: &str, name: &str, default_val: bool) -> bool {
    match get_attr_local(attrs_raw, name) {
        Some("1") | Some("true") | Some("TRUE") => true,
        Some("0") | Some("false") | Some("FALSE") => false,
        _ => default_val,
    }
}

fn parse_argb_hex(raw: &str) -> Option<u32> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() == 8 {
        u32::from_str_radix(hex, 16).ok()
    } else if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok().map(|v| 0xFF00_0000 | v)
    } else {
        None
    }
}

/// Serializes worksheet scenarios into standard ECMA-376 `<scenarios>` XML.
pub fn serialize_scenarios_xml(scenarios: &[&ScenarioSpec]) -> String {
    if scenarios.is_empty() {
        return String::new();
    }
    let mut out = String::from("<scenarios current=\"0\" show=\"0\">");
    for sc in scenarios.iter().take(MAX_SCENARIOS_PER_SHEET) {
        let count = sc.changing_cells.len().min(MAX_SCENARIO_INPUT_CELLS);
        let _ = write!(
            out,
            "<scenario name=\"{}\" locked=\"{}\" hidden=\"{}\" count=\"{}\"",
            xml_escape(&sc.name),
            if sc.locked { "1" } else { "0" },
            if sc.hidden { "1" } else { "0" },
            count
        );
        if !sc.author.is_empty() {
            let _ = write!(out, " user=\"{}\"", xml_escape(&sc.author));
        }
        if !sc.comment.is_empty() {
            let _ = write!(out, " comment=\"{}\"", xml_escape(&sc.comment));
        }
        out.push('>');
        for cell in sc.changing_cells.iter().take(MAX_SCENARIO_INPUT_CELLS) {
            let val_s = match &cell.value {
                CellValue::Blank => String::new(),
                CellValue::Number(n) => format!("{}", n),
                CellValue::Bool(b) => {
                    if *b {
                        "TRUE".to_owned()
                    } else {
                        "FALSE".to_owned()
                    }
                }
                CellValue::Text(s) => s.clone(),
                CellValue::Error(e) => e.as_excel_str().to_owned(),
            };
            let _ = write!(
                out,
                "<inputCells r=\"{}\" val=\"{}\"/>",
                cell.addr.to_a1(),
                xml_escape(&val_s)
            );
        }
        out.push_str("</scenario>");
    }
    out.push_str("</scenarios>");
    out
}

/// Parses ECMA-376 `<scenarios>` elements from worksheet XML with Fail-Closed bounds.
pub fn parse_scenarios_xml(xml: &str, sheet: SheetId) -> Vec<ScenarioSpec> {
    let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cur: Option<ScenarioSpec> = None;

    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "scenario",
                attrs_raw,
                self_closing,
                ..
            } => {
                if out.len() >= MAX_SCENARIOS_PER_SHEET {
                    break;
                }
                let name = get_attr_local(attrs_raw, "name")
                    .map(xml_unescape)
                    .unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let spec = ScenarioSpec {
                    name,
                    author: get_attr_local(attrs_raw, "user")
                        .map(xml_unescape)
                        .unwrap_or_default(),
                    comment: get_attr_local(attrs_raw, "comment")
                        .map(xml_unescape)
                        .unwrap_or_default(),
                    locked: parse_bool_attr(attrs_raw, "locked", true),
                    hidden: parse_bool_attr(attrs_raw, "hidden", false),
                    changing_cells: Vec::new(),
                };
                if self_closing {
                    out.push(spec);
                } else {
                    cur = Some(spec);
                }
            }
            XmlEvent::StartElement {
                local_name: "inputCells",
                attrs_raw,
                ..
            } => {
                if let Some(ref mut sc) = cur {
                    if sc.changing_cells.len() >= MAX_SCENARIO_INPUT_CELLS {
                        continue;
                    }
                    let Some(addr) = get_attr_local(attrs_raw, "r")
                        .and_then(|r| CellAddr::from_a1(r.trim()).ok())
                    else {
                        continue;
                    };
                    let val_raw = get_attr_local(attrs_raw, "val")
                        .map(xml_unescape)
                        .unwrap_or_default();
                    let value = if val_raw.is_empty() {
                        CellValue::Blank
                    } else if val_raw.eq_ignore_ascii_case("TRUE") {
                        CellValue::Bool(true)
                    } else if val_raw.eq_ignore_ascii_case("FALSE") {
                        CellValue::Bool(false)
                    } else if let Ok(n) = val_raw.trim().parse::<f64>() {
                        if n.is_finite() {
                            CellValue::Number(n)
                        } else {
                            CellValue::Text(val_raw)
                        }
                    } else {
                        CellValue::Text(val_raw)
                    };
                    sc.changing_cells
                        .push(ScenarioCellEntry { sheet, addr, value });
                }
            }
            XmlEvent::EndElement {
                local_name: "scenario",
                ..
            } => {
                if let Some(sc) = cur.take() {
                    out.push(sc);
                }
            }
            _ => {}
        }
    }
    out
}

/// Serializes ignored error rules into standard ECMA-376 `<ignoredErrors>` XML.
pub fn serialize_ignored_errors_xml(entries: &[IgnoredErrorEntry]) -> String {
    let valid: Vec<&IgnoredErrorEntry> = entries
        .iter()
        .filter(|e| !e.sqref.0.is_empty() && e.has_any_flag())
        .take(MAX_IGNORED_ERRORS_PER_SHEET)
        .collect();
    if valid.is_empty() {
        return String::new();
    }
    let mut out = String::from("<ignoredErrors>");
    for e in valid {
        let _ = write!(
            out,
            "<ignoredError sqref=\"{}\"",
            xml_escape(&format_sqref(&e.sqref))
        );
        if e.eval_error {
            out.push_str(" evalError=\"1\"");
        }
        if e.two_digit_text_year {
            out.push_str(" twoDigitTextYear=\"1\"");
        }
        if e.number_stored_as_text {
            out.push_str(" numberStoredAsText=\"1\"");
        }
        if e.formula {
            out.push_str(" formula=\"1\"");
        }
        if e.formula_range {
            out.push_str(" formulaRange=\"1\"");
        }
        if e.unlocked_formula {
            out.push_str(" unlockedFormula=\"1\"");
        }
        if e.empty_cell_reference {
            out.push_str(" emptyCellReference=\"1\"");
        }
        if e.list_data_validation {
            out.push_str(" listDataValidation=\"1\"");
        }
        if e.calculated_column {
            out.push_str(" calculatedColumn=\"1\"");
        }
        out.push_str("/>");
    }
    out.push_str("</ignoredErrors>");
    out
}

/// Parses standard ECMA-376 `<ignoredErrors>` entries from worksheet XML with Fail-Closed bounds.
pub fn parse_ignored_errors_xml(xml: &str) -> Vec<IgnoredErrorEntry> {
    let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "ignoredError",
                attrs_raw,
                ..
            } => {
                if out.len() >= MAX_IGNORED_ERRORS_PER_SHEET {
                    break;
                }
                let Some(sq_raw) = get_attr_local(attrs_raw, "sqref").map(xml_unescape) else {
                    continue;
                };
                let sqref = parse_sqref(&sq_raw);
                if sqref.0.is_empty() {
                    continue;
                }
                let entry = IgnoredErrorEntry {
                    sqref,
                    eval_error: parse_bool_attr(attrs_raw, "evalError", false),
                    two_digit_text_year: parse_bool_attr(attrs_raw, "twoDigitTextYear", false),
                    number_stored_as_text: parse_bool_attr(attrs_raw, "numberStoredAsText", false),
                    formula: parse_bool_attr(attrs_raw, "formula", false),
                    formula_range: parse_bool_attr(attrs_raw, "formulaRange", false),
                    unlocked_formula: parse_bool_attr(attrs_raw, "unlockedFormula", false),
                    empty_cell_reference: parse_bool_attr(attrs_raw, "emptyCellReference", false),
                    list_data_validation: parse_bool_attr(attrs_raw, "listDataValidation", false),
                    calculated_column: parse_bool_attr(attrs_raw, "calculatedColumn", false),
                };
                if entry.has_any_flag() {
                    out.push(entry);
                }
            }
            _ => {}
        }
    }
    out
}

/// Serializes workbook Watch Window entries into an OOXML `<ext>` fragment for `xl/workbook.xml`.
pub fn serialize_watch_window_ext_xml(entries: &[WatchWindowEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut out = format!("<ext uri=\"{}\"><watchWindow>", WATCH_WINDOW_EXT_URI);
    for w in entries.iter().take(MAX_WATCH_ENTRIES) {
        let _ = write!(
            out,
            "<watch sheet=\"{}\" r=\"{}\"/>",
            xml_escape(&w.sheet_name),
            w.addr.to_a1()
        );
    }
    out.push_str("</watchWindow></ext>");
    out
}

/// Parses Watch Window entries from `xl/workbook.xml` `<extLst>` with Fail-Closed bounds.
pub fn parse_watch_window_ext_xml(xml: &str) -> Vec<WatchWindowEntry> {
    if !xml.contains("watchWindow") && !xml.contains("<watch ") {
        return Vec::new();
    }
    let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut in_watch_window = false;
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "watchWindow",
                self_closing: false,
                ..
            } => {
                in_watch_window = true;
            }
            XmlEvent::EndElement {
                local_name: "watchWindow",
                ..
            } => {
                in_watch_window = false;
            }
            XmlEvent::StartElement {
                local_name: "watch",
                attrs_raw,
                ..
            } if in_watch_window => {
                if out.len() >= MAX_WATCH_ENTRIES {
                    break;
                }
                let Some(sheet_name) = get_attr_local(attrs_raw, "sheet").map(xml_unescape) else {
                    continue;
                };
                let Some(addr) = get_attr_local(attrs_raw, "r")
                    .or_else(|| get_attr_local(attrs_raw, "ref"))
                    .and_then(|r| CellAddr::from_a1(r.trim()).ok())
                else {
                    continue;
                };
                out.push(WatchWindowEntry { sheet_name, addr });
            }
            _ => {}
        }
    }
    out
}

/// Parses OOXML `<x14:sparklineGroups>` extension blocks from worksheet XML with Fail-Closed bounds.
pub fn parse_sparkline_groups_ooxml(xml: &str) -> Vec<SparklineGroupSpec> {
    if !xml.contains("sparklineGroup") {
        return Vec::new();
    }
    let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    let mut cur_group: Option<SparklineGroupSpec> = None;
    let mut in_sparkline = false;
    let mut cur_f = String::new();
    let mut cur_sqref = String::new();
    let mut in_f = false;
    let mut in_sqref = false;

    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "sparklineGroup",
                attrs_raw,
                self_closing,
                ..
            } => {
                if groups.len() >= MAX_SPARKLINE_GROUPS {
                    break;
                }
                let kind = get_attr_local(attrs_raw, "type")
                    .map(SparklineKind::from_ooxml_str)
                    .unwrap_or(SparklineKind::Line);
                let empty_mode = match get_attr_local(attrs_raw, "displayEmptyCellsAs") {
                    Some("zero") => SparklineEmptyMode::Zero,
                    Some("span") => SparklineEmptyMode::Span,
                    _ => SparklineEmptyMode::Gaps,
                };
                let mut g =
                    SparklineGroupSpec::new_line(format!("spk-{}", groups.len() + 1), Vec::new());
                g.kind = kind;
                g.empty_mode = empty_mode;
                g.show_markers = parse_bool_attr(attrs_raw, "markers", false);
                g.show_high = parse_bool_attr(attrs_raw, "high", false);
                g.show_low = parse_bool_attr(attrs_raw, "low", false);
                g.show_first = parse_bool_attr(attrs_raw, "first", false);
                g.show_last = parse_bool_attr(attrs_raw, "last", false);
                g.show_negative = parse_bool_attr(attrs_raw, "negative", false);
                g.display_x_axis = parse_bool_attr(attrs_raw, "displayXAxis", false);
                g.display_hidden = parse_bool_attr(attrs_raw, "displayHidden", false);
                g.right_to_left = parse_bool_attr(attrs_raw, "rightToLeft", false);
                g.palette = SparklinePalette::default();
                if self_closing {
                    groups.push(g);
                } else {
                    cur_group = Some(g);
                }
            }
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => {
                if let Some(ref mut g) = cur_group {
                    match local_name {
                        "colorSeries" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.series_argb = c;
                            }
                        }
                        "colorNegative" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.negative_argb = c;
                            }
                        }
                        "colorAxis" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.axis_argb = c;
                            }
                        }
                        "colorMarkers" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.markers_argb = c;
                            }
                        }
                        "colorFirst" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.first_argb = c;
                            }
                        }
                        "colorLast" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.last_argb = c;
                            }
                        }
                        "colorHigh" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.high_argb = c;
                            }
                        }
                        "colorLow" => {
                            if let Some(c) =
                                get_attr_local(attrs_raw, "rgb").and_then(parse_argb_hex)
                            {
                                g.palette.low_argb = c;
                            }
                        }
                        "sparkline" if !self_closing => {
                            in_sparkline = true;
                            cur_f.clear();
                            cur_sqref.clear();
                        }
                        "f" if in_sparkline && !self_closing => {
                            in_f = true;
                        }
                        "sqref" if in_sparkline && !self_closing => {
                            in_sqref = true;
                        }
                        _ => {}
                    }
                }
            }
            XmlEvent::Text(txt) => {
                if in_f {
                    cur_f.push_str(&xml_unescape(txt));
                } else if in_sqref {
                    cur_sqref.push_str(&xml_unescape(txt));
                }
            }
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "f" => in_f = false,
                "sqref" => in_sqref = false,
                "sparkline" => {
                    in_sparkline = false;
                    if let Some(ref mut g) = cur_group {
                        if g.items.len() < MAX_SPARKLINES_PER_GROUP {
                            if let Ok(location) = CellAddr::from_a1(cur_sqref.trim()) {
                                let (data_sheet, range_part) = match cur_f.find('!') {
                                    Some(bang) => (
                                        Some(
                                            cur_f[..bang]
                                                .trim()
                                                .trim_matches('\'')
                                                .replace("''", "'"),
                                        ),
                                        cur_f[bang + 1..].trim(),
                                    ),
                                    None => (None, cur_f.trim()),
                                };
                                let rect_opt = if range_part.contains(':') {
                                    CellRect::from_a1_range(range_part).ok()
                                } else {
                                    CellAddr::from_a1(range_part).ok().map(CellRect::single)
                                };
                                if let Some(data_rect) = rect_opt {
                                    g.items.push(SparklineItemSpec {
                                        data_sheet,
                                        data_rect,
                                        location,
                                    });
                                }
                            }
                        }
                    }
                }
                "sparklineGroup" => {
                    if let Some(g) = cur_group.take() {
                        if !g.items.is_empty() {
                            groups.push(g);
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    groups
}

/// Serializes manual row page breaks into standard ECMA-376 `<rowBreaks>` XML.
pub fn serialize_row_breaks_xml(breaks: &[u32]) -> String {
    if breaks.is_empty() {
        return String::new();
    }
    let count = breaks.len().min(MAX_MANUAL_BREAKS);
    let mut out = format!(
        "<rowBreaks count=\"{}\" manualBreakCount=\"{}\">",
        count, count
    );
    for &br in breaks.iter().take(MAX_MANUAL_BREAKS) {
        let _ = write!(
            out,
            "<brk id=\"{}\" max=\"{}\" man=\"1\"/>",
            br, EXCEL_MAX_COLS
        );
    }
    out.push_str("</rowBreaks>");
    out
}

/// Serializes manual column page breaks into standard ECMA-376 `<colBreaks>` XML.
pub fn serialize_col_breaks_xml(breaks: &[u16]) -> String {
    if breaks.is_empty() {
        return String::new();
    }
    let count = breaks.len().min(MAX_MANUAL_BREAKS);
    let mut out = format!(
        "<colBreaks count=\"{}\" manualBreakCount=\"{}\">",
        count, count
    );
    for &bc in breaks.iter().take(MAX_MANUAL_BREAKS) {
        let _ = write!(
            out,
            "<brk id=\"{}\" max=\"{}\" man=\"1\"/>",
            bc, EXCEL_MAX_ROWS
        );
    }
    out.push_str("</colBreaks>");
    out
}

/// Parses `<rowBreaks>` and `<colBreaks>` manual page breaks from worksheet XML.
pub fn parse_row_col_breaks_xml(xml: &str) -> (Vec<u32>, Vec<u16>) {
    if !xml.contains("<rowBreaks") && !xml.contains("<colBreaks") {
        return (Vec::new(), Vec::new());
    }
    let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) else {
        return (Vec::new(), Vec::new());
    };
    let mut row_breaks = Vec::new();
    let mut col_breaks = Vec::new();
    let mut mode = 0u8; // 1 = rowBreaks, 2 = colBreaks
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "rowBreaks",
                self_closing: false,
                ..
            } => mode = 1,
            XmlEvent::StartElement {
                local_name: "colBreaks",
                self_closing: false,
                ..
            } => mode = 2,
            XmlEvent::EndElement {
                local_name: "rowBreaks" | "colBreaks",
                ..
            } => mode = 0,
            XmlEvent::StartElement {
                local_name: "brk",
                attrs_raw,
                ..
            } => {
                if mode == 1 && row_breaks.len() < MAX_MANUAL_BREAKS {
                    if let Some(id) = get_attr_local(attrs_raw, "id")
                        .and_then(|s| s.trim().parse::<u32>().ok())
                        .filter(|&v| (1..=EXCEL_MAX_ROWS).contains(&v))
                    {
                        row_breaks.push(id);
                    }
                } else if mode == 2 && col_breaks.len() < MAX_MANUAL_BREAKS {
                    if let Some(id) = get_attr_local(attrs_raw, "id")
                        .and_then(|s| s.trim().parse::<u16>().ok())
                        .filter(|&v| (1..=EXCEL_MAX_COLS).contains(&v))
                    {
                        col_breaks.push(id);
                    }
                }
            }
            _ => {}
        }
    }
    row_breaks.sort_unstable();
    row_breaks.dedup();
    col_breaks.sort_unstable();
    col_breaks.dedup();
    (row_breaks, col_breaks)
}

/// Applies `SheetOutlineSpec` (`outlinePr`, `<row outlineLevel=... collapsed=...>`, `<col outlineLevel=... collapsed=...>`)
/// onto serialized worksheet XML in standard ECMA-376 form.
pub fn apply_outline_to_worksheet_xml(ws_xml: &str, outline: &SheetOutlineSpec) -> String {
    let mut out = ws_xml.to_owned();

    // 1. <outlinePr> inside <sheetPr>
    if !outline.summary_below || !outline.summary_right {
        let mut opr = String::from("<outlinePr");
        if !outline.summary_below {
            opr.push_str(" summaryBelow=\"0\"");
        }
        if !outline.summary_right {
            opr.push_str(" summaryRight=\"0\"");
        }
        opr.push_str("/>");
        if !out.contains("<outlinePr") {
            if let Some(pos) = out.find("</sheetPr>") {
                out.insert_str(pos, &opr);
            } else if let Some(pos) = out.find("<dimension") {
                out.insert_str(pos, &format!("<sheetPr>{}</sheetPr>", opr));
            }
        }
    }

    // 2. Patch <row r="N" ...> with outlineLevel / collapsed (and append missing outlined rows)
    if !outline.row_levels.is_empty() || !outline.row_collapsed.is_empty() {
        let mut seen_rows: BTreeSet<u32> = BTreeSet::new();
        let mut rebuilt = String::with_capacity(out.len() + outline.row_levels.len() * 24);
        let mut cursor = 0usize;
        while let Some(rel) = out[cursor..].find("<row ") {
            let start = cursor + rel;
            rebuilt.push_str(&out[cursor..start]);
            let Some(gt_rel) = out[start..].find('>') else {
                rebuilt.push_str(&out[start..]);
                cursor = out.len();
                break;
            };
            let end = start + gt_rel;
            let tag = &out[start..=end];
            let row_num = get_attr_local(&tag[4..tag.len().saturating_sub(1)], "r")
                .and_then(|s| s.trim().parse::<u32>().ok());
            if let Some(rn) = row_num {
                let lv = outline.row_levels.get(&rn).copied().unwrap_or(0);
                let col_flag = outline.row_collapsed.get(&rn).copied().unwrap_or(false);
                if lv > 0 || col_flag {
                    seen_rows.insert(rn);
                    let self_close = tag.ends_with("/>");
                    let head_end = if self_close {
                        tag.len() - 2
                    } else {
                        tag.len() - 1
                    };
                    rebuilt.push_str(&tag[..head_end]);
                    if lv > 0 && !tag.contains("outlineLevel=") {
                        let _ = write!(rebuilt, " outlineLevel=\"{}\"", lv);
                    }
                    if col_flag && !tag.contains("collapsed=") {
                        rebuilt.push_str(" collapsed=\"1\"");
                    }
                    rebuilt.push_str(if self_close { "/>" } else { ">" });
                    cursor = end + 1;
                    continue;
                }
            }
            rebuilt.push_str(tag);
            cursor = end + 1;
        }
        rebuilt.push_str(&out[cursor..]);
        out = rebuilt;

        // Emit empty <row r="N" outlineLevel="L"/> tags for outlined rows that had no populated cells
        let mut missing_rows = String::new();
        for (&rn, &lv) in &outline.row_levels {
            if lv > 0 && !seen_rows.contains(&rn) {
                let collapsed = outline.row_collapsed.get(&rn).copied().unwrap_or(false);
                let _ = write!(missing_rows, "<row r=\"{}\" outlineLevel=\"{}\"", rn, lv);
                if collapsed {
                    missing_rows.push_str(" collapsed=\"1\"");
                }
                missing_rows.push_str("/>");
            }
        }
        if !missing_rows.is_empty() {
            if let Some(pos) = out.find("</sheetData>") {
                out.insert_str(pos, &missing_rows);
            }
        }
    }

    // 3. Patch existing <col> tags with outlineLevel/collapsed (preserving width/style/hidden)
    //    and append new <col> tags only for outlined columns not covered by any existing <col> span.
    if !outline.col_levels.is_empty() || !outline.col_collapsed.is_empty() {
        let mut covered_cols: BTreeSet<u16> = BTreeSet::new();
        if let (Some(cols_start), Some(cols_end)) = (out.find("<cols>"), out.find("</cols>")) {
            let inner = &out[cols_start + "<cols>".len()..cols_end];
            let mut patched_inner = String::with_capacity(inner.len() + 64);
            let mut cursor = 0usize;
            while let Some(rel) = inner[cursor..].find("<col ") {
                let start = cursor + rel;
                patched_inner.push_str(&inner[cursor..start]);
                let Some(gt_rel) = inner[start..].find('>') else {
                    patched_inner.push_str(&inner[start..]);
                    cursor = inner.len();
                    break;
                };
                let end = start + gt_rel;
                let tag = &inner[start..=end];
                let attrs = &tag[4..tag.len().saturating_sub(1)];
                let min_c = get_attr_local(attrs, "min")
                    .and_then(|s| s.trim().parse::<u16>().ok())
                    .unwrap_or(1);
                let max_c = get_attr_local(attrs, "max")
                    .and_then(|s| s.trim().parse::<u16>().ok())
                    .unwrap_or(min_c);

                let mut any_outlined = false;
                for c in min_c..=max_c.min(min_c.saturating_add(512)) {
                    if outline.col_levels.contains_key(&c) || outline.col_collapsed.contains_key(&c)
                    {
                        any_outlined = true;
                        covered_cols.insert(c);
                    }
                }
                if any_outlined && min_c == max_c {
                    let lv = outline.col_levels.get(&min_c).copied().unwrap_or(0);
                    let col_flag = outline.col_collapsed.get(&min_c).copied().unwrap_or(false);
                    let self_close = tag.ends_with("/>");
                    let head_end = if self_close {
                        tag.len() - 2
                    } else {
                        tag.len() - 1
                    };
                    patched_inner.push_str(&tag[..head_end]);
                    if lv > 0 && !tag.contains("outlineLevel=") {
                        let _ = write!(patched_inner, " outlineLevel=\"{}\"", lv);
                    }
                    if col_flag && !tag.contains("collapsed=") {
                        patched_inner.push_str(" collapsed=\"1\"");
                    }
                    patched_inner.push_str(if self_close { "/>" } else { ">" });
                } else if any_outlined {
                    let first_lv = outline.col_levels.get(&min_c).copied().unwrap_or(0);
                    let first_col = outline.col_collapsed.get(&min_c).copied().unwrap_or(false);
                    let uniform = (min_c..=max_c.min(min_c.saturating_add(512))).all(|c| {
                        outline.col_levels.get(&c).copied().unwrap_or(0) == first_lv
                            && outline.col_collapsed.get(&c).copied().unwrap_or(false) == first_col
                    });
                    if uniform {
                        let self_close = tag.ends_with("/>");
                        let head_end = if self_close {
                            tag.len() - 2
                        } else {
                            tag.len() - 1
                        };
                        patched_inner.push_str(&tag[..head_end]);
                        if first_lv > 0 && !tag.contains("outlineLevel=") {
                            let _ = write!(patched_inner, " outlineLevel=\"{}\"", first_lv);
                        }
                        if first_col && !tag.contains("collapsed=") {
                            patched_inner.push_str(" collapsed=\"1\"");
                        }
                        patched_inner.push_str(if self_close { "/>" } else { ">" });
                    } else {
                        patched_inner.push_str(tag);
                    }
                } else {
                    patched_inner.push_str(tag);
                }
                cursor = end + 1;
            }
            patched_inner.push_str(&inner[cursor..]);
            let mut rebuilt = String::with_capacity(out.len() + 64);
            rebuilt.push_str(&out[..cols_start + "<cols>".len()]);
            rebuilt.push_str(&patched_inner);
            rebuilt.push_str(&out[cols_end..]);
            out = rebuilt;
        }

        let mut col_xml = String::new();
        for (&c, &lv) in &outline.col_levels {
            if lv == 0 || covered_cols.contains(&c) {
                continue;
            }
            let collapsed = outline.col_collapsed.get(&c).copied().unwrap_or(false);
            let _ = write!(
                col_xml,
                "<col min=\"{}\" max=\"{}\" width=\"11.5\" outlineLevel=\"{}\"",
                c, c, lv
            );
            if collapsed {
                col_xml.push_str(" collapsed=\"1\"");
            }
            col_xml.push_str("/>");
        }
        if !col_xml.is_empty() {
            if let Some(pos) = out.find("</cols>") {
                out.insert_str(pos, &col_xml);
            } else if let Some(pos) = out.find("<sheetData") {
                out.insert_str(pos, &format!("<cols>{}</cols>", col_xml));
            }
        }
    }

    out
}

/// Parses standard ECMA-376 outline grouping attributes (`outlinePr`, `row/@outlineLevel`, `col/@outlineLevel`)
/// from worksheet XML.
pub fn parse_outline_from_worksheet_xml(ws_xml: &str) -> Option<SheetOutlineSpec> {
    if !ws_xml.contains("outlineLevel") && !ws_xml.contains("<outlinePr") {
        return None;
    }
    let Ok(mut reader) = XmlTokenReader::with_max_depth(ws_xml, MAX_XML_DEPTH) else {
        return None;
    };
    let mut spec = SheetOutlineSpec::new();
    let mut found = false;

    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "outlinePr",
                attrs_raw,
                ..
            } => {
                spec.summary_below = parse_bool_attr(attrs_raw, "summaryBelow", true);
                spec.summary_right = parse_bool_attr(attrs_raw, "summaryRight", true);
                if !spec.summary_below || !spec.summary_right {
                    found = true;
                }
            }
            XmlEvent::StartElement {
                local_name: "row",
                attrs_raw,
                ..
            } => {
                if let Some(rn) = get_attr_local(attrs_raw, "r")
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .filter(|&v| (1..=EXCEL_MAX_ROWS).contains(&v))
                {
                    if let Some(lv) = get_attr_local(attrs_raw, "outlineLevel")
                        .and_then(|s| s.trim().parse::<u8>().ok())
                        .filter(|&v| v > 0 && v <= 7)
                    {
                        spec.row_levels.insert(rn, lv);
                        found = true;
                    }
                    if parse_bool_attr(attrs_raw, "collapsed", false) {
                        spec.row_collapsed.insert(rn, true);
                        found = true;
                    }
                }
            }
            XmlEvent::StartElement {
                local_name: "col",
                attrs_raw,
                ..
            } => {
                let lv = get_attr_local(attrs_raw, "outlineLevel")
                    .and_then(|s| s.trim().parse::<u8>().ok())
                    .filter(|&v| v > 0 && v <= 7);
                let collapsed = parse_bool_attr(attrs_raw, "collapsed", false);
                if lv.is_some() || collapsed {
                    let min_c = get_attr_local(attrs_raw, "min")
                        .and_then(|s| s.trim().parse::<u16>().ok())
                        .unwrap_or(1);
                    let max_c = get_attr_local(attrs_raw, "max")
                        .and_then(|s| s.trim().parse::<u16>().ok())
                        .unwrap_or(min_c)
                        .min(EXCEL_MAX_COLS);
                    // Cap span expansion to prevent DoS on a single <col min="1" max="16384"> tag
                    let span_end = max_c.min(min_c.saturating_add(512));
                    for c in min_c..=span_end {
                        if let Some(l) = lv {
                            spec.col_levels.insert(c, l);
                            found = true;
                        }
                        if collapsed {
                            spec.col_collapsed.insert(c, true);
                            found = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if found {
        Some(spec)
    } else {
        None
    }
}

/// Appends an `<ext ...>...</ext>` entry into `<extLst>` before `close_tag` (e.g. `</worksheet>` or `</workbook>`).
pub fn inject_ext_entry(xml: &str, close_tag: &str, ext_xml: &str) -> String {
    if ext_xml.is_empty() {
        return xml.to_owned();
    }
    if let Some(pos) = xml.rfind("</extLst>") {
        let mut out = String::with_capacity(xml.len() + ext_xml.len());
        out.push_str(&xml[..pos]);
        out.push_str(ext_xml);
        out.push_str(&xml[pos..]);
        return out;
    }
    if let Some(pos) = xml.rfind(close_tag) {
        let mut out = String::with_capacity(xml.len() + ext_xml.len() + 17);
        out.push_str(&xml[..pos]);
        out.push_str("<extLst>");
        out.push_str(ext_xml);
        out.push_str("</extLst>");
        out.push_str(&xml[pos..]);
        return out;
    }
    xml.to_owned()
}

/// Wraps `<x14:sparklineGroups>` in a standard ECMA-376 worksheet `<ext>` element.
pub fn serialize_sparkline_ext_xml(groups: &[SparklineGroupSpec]) -> String {
    let body = serialize_sparkline_groups_ooxml(groups);
    if body.is_empty() {
        return String::new();
    }
    format!(
        "<ext uri=\"{}\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\">{}</ext>",
        SPARKLINE_EXT_URI, body
    )
}

fn ensure_content_type_override(
    parts: &mut BTreeMap<String, Vec<u8>>,
    part_name: &str,
    content_type: &str,
) {
    let Some(ct_bytes) = parts.get_mut("[Content_Types].xml") else {
        return;
    };
    let Ok(ct_str) = std::str::from_utf8(ct_bytes) else {
        return;
    };
    let needle = format!("PartName=\"{}\"", part_name);
    if ct_str.contains(&needle) {
        return;
    }
    if let Some(pos) = ct_str.rfind("</Types>") {
        let entry = format!(
            "<Override PartName=\"{}\" ContentType=\"{}\"/>",
            xml_escape(part_name),
            xml_escape(content_type)
        );
        let mut out = String::with_capacity(ct_str.len() + entry.len());
        out.push_str(&ct_str[..pos]);
        out.push_str(&entry);
        out.push_str(&ct_str[pos..]);
        *ct_bytes = out.into_bytes();
    }
}

fn add_part_relationship(
    parts: &mut BTreeMap<String, Vec<u8>>,
    rels_path: &str,
    rel_type: &str,
    target: &str,
) -> String {
    let existing = parts
        .get(rels_path)
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(str::to_owned);
    let mut max_id = 0u32;
    if let Some(ref xml) = existing {
        if let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) {
            while let Ok(ev) = reader.next_event() {
                if let XmlEvent::StartElement {
                    local_name: "Relationship",
                    attrs_raw,
                    ..
                } = ev
                {
                    if let Some(id) = get_attr_local(attrs_raw, "Id") {
                        if let Some(num) =
                            id.strip_prefix("rId").and_then(|s| s.parse::<u32>().ok())
                        {
                            max_id = max_id.max(num);
                        }
                    }
                } else if matches!(ev, XmlEvent::Eof) {
                    break;
                }
            }
        }
    }
    let rid = format!("rId{}", max_id + 1);
    let rel_tag = format!(
        "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>",
        rid,
        xml_escape(rel_type),
        xml_escape(target)
    );
    let updated = match existing {
        Some(xml) if xml.contains("</Relationships>") => {
            if let Some(pos) = xml.rfind("</Relationships>") {
                let mut s = String::with_capacity(xml.len() + rel_tag.len());
                s.push_str(&xml[..pos]);
                s.push_str(&rel_tag);
                s.push_str(&xml[pos..]);
                s
            } else {
                xml
            }
        }
        _ => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
            rel_tag
        ),
    };
    parts.insert(rels_path.to_owned(), updated.into_bytes());
    rid
}

fn ensure_worksheet_r_xmlns(ws_xml: &mut String) {
    if !ws_xml.contains("xmlns:r=") {
        if let Some(pos) = ws_xml.find("<worksheet ") {
            let ins = pos + "<worksheet ".len();
            ws_xml.insert_str(
                ins,
                "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
            );
        }
    }
}

fn chart_spec_to_ooxml(chart: &ChartSpec, sheets: &[SparseSheet]) -> OoxmlChartSpace {
    let sheet_range_formula = |sid: SheetId, rect: CellRect| -> String {
        let name = sheets
            .get(sid.0 as usize)
            .map(|s| quote_sheet_name(&s.name))
            .unwrap_or_else(|| "Sheet1".to_owned());
        format!(
            "{}!${}${}:${}${}",
            name,
            xlsx6_grid::col_to_letters(rect.min_col),
            rect.min_row,
            xlsx6_grid::col_to_letters(rect.max_col),
            rect.max_row
        )
    };
    let series: Vec<OoxmlChartSeries> = chart
        .series
        .iter()
        .enumerate()
        .map(|(idx, s)| OoxmlChartSeries {
            idx: idx as u32,
            order: idx as u32,
            title_formula: None,
            title_literal: Some(s.name.clone()),
            cat_formula: s
                .categories_range
                .map(|(sid, r)| sheet_range_formula(sid, r)),
            cat_cache: Vec::new(),
            val_formula: Some(sheet_range_formula(s.values_range.0, s.values_range.1)),
            val_cache: Vec::new(),
            x_val_formula: s.x_values_range.map(|(sid, r)| sheet_range_formula(sid, r)),
            x_val_cache: Vec::new(),
            fill_color: None,
            show_data_labels: s.show_data_labels,
            trendline: s.trendline.as_ref().map(|tl| {
                let (kind, order, period) = match tl.kind {
                    TrendlineKind::Linear => ("linear".to_owned(), None, None),
                    TrendlineKind::Exponential => ("exp".to_owned(), None, None),
                    TrendlineKind::Logarithmic => ("log".to_owned(), None, None),
                    TrendlineKind::Power => ("power".to_owned(), None, None),
                    TrendlineKind::Polynomial { degree } => {
                        ("poly".to_owned(), Some(degree.clamp(2, 6) as u8), None)
                    }
                    TrendlineKind::MovingAverage { period } => (
                        "movingAvg".to_owned(),
                        None,
                        Some(period.clamp(2, 255) as u16),
                    ),
                };
                OoxmlChartTrendline {
                    kind,
                    order,
                    period,
                    display_eq: tl.display_equation,
                    display_r_sqr: tl.display_r_squared,
                }
            }),
        })
        .collect();

    let legend_pos = match chart.legend {
        LegendPlacement::None => None,
        LegendPlacement::Right => Some("r".to_owned()),
        LegendPlacement::Bottom => Some("b".to_owned()),
        LegendPlacement::Top => Some("t".to_owned()),
        LegendPlacement::Left => Some("l".to_owned()),
    };

    let _ = chart.y_axis.scale == AxisScaleKind::Log10;
    OoxmlChartSpace {
        title: chart.title.clone(),
        legend_pos,
        plots: vec![OoxmlChartPlot {
            kind: chart.kind.to_ooxml_plot_kind(),
            series,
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
                title: chart.x_axis.title.clone(),
                num_fmt: chart.x_axis.num_fmt.clone(),
                min: chart.x_axis.min_override,
                max: chart.x_axis.max_override,
                major_unit: chart.x_axis.major_unit_override,
                show_major_gridlines: chart.x_axis.show_major_gridlines,
                deleted: false,
            },
            OoxmlChartAxis {
                id: 200,
                cross_ax: 100,
                is_value_axis: true,
                pos: OoxmlAxisPosition::Left,
                title: chart.y_axis.title.clone(),
                num_fmt: chart.y_axis.num_fmt.clone(),
                min: chart.y_axis.min_override,
                max: chart.y_axis.max_override,
                major_unit: chart.y_axis.major_unit_override,
                show_major_gridlines: chart.y_axis.show_major_gridlines,
                deleted: false,
            },
        ],
        plot_vis_only: true,
        disp_blanks_as: "gap".to_owned(),
        pivot_source: None,
    }
}

fn summary_fn_to_ooxml(f: PivotSummaryFn) -> PivotSubtotalKind {
    match f {
        PivotSummaryFn::Sum => PivotSubtotalKind::Sum,
        PivotSummaryFn::Count => PivotSubtotalKind::Count,
        PivotSummaryFn::Average => PivotSubtotalKind::Average,
        PivotSummaryFn::Max => PivotSubtotalKind::Max,
        PivotSummaryFn::Min => PivotSubtotalKind::Min,
        PivotSummaryFn::Product => PivotSubtotalKind::Product,
        PivotSummaryFn::CountNums => PivotSubtotalKind::CountNums,
        PivotSummaryFn::StdDev => PivotSubtotalKind::StdDev,
        PivotSummaryFn::StdDevP => PivotSubtotalKind::StdDevP,
        PivotSummaryFn::Var => PivotSubtotalKind::Var,
        PivotSummaryFn::VarP => PivotSubtotalKind::VarP,
    }
}

fn ooxml_subtotal_to_summary_fn(k: PivotSubtotalKind) -> PivotSummaryFn {
    match k {
        PivotSubtotalKind::Count => PivotSummaryFn::Count,
        PivotSubtotalKind::Average => PivotSummaryFn::Average,
        PivotSubtotalKind::Max => PivotSummaryFn::Max,
        PivotSubtotalKind::Min => PivotSummaryFn::Min,
        PivotSubtotalKind::Product => PivotSummaryFn::Product,
        PivotSubtotalKind::CountNums => PivotSummaryFn::CountNums,
        PivotSubtotalKind::StdDev => PivotSummaryFn::StdDev,
        PivotSubtotalKind::StdDevP => PivotSummaryFn::StdDevP,
        PivotSubtotalKind::Var => PivotSummaryFn::Var,
        PivotSubtotalKind::VarP => PivotSummaryFn::VarP,
        _ => PivotSummaryFn::Sum,
    }
}

/// Serializes `PivotSlicerSpec` items into standard OOXML `xl/slicers/slicer{N}.xml`.
pub fn serialize_slicers_xml(slicers: &[&PivotSlicerSpec]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<slicers xmlns=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\">",
    );
    for (idx, sl) in slicers.iter().take(MAX_SLICERS).enumerate() {
        let linked = sl.linked_pivots.join(",");
        let active = sl
            .active_items
            .as_ref()
            .map(|set| set.iter().cloned().collect::<Vec<_>>().join(","))
            .unwrap_or_default();
        let _ = write!(
            out,
            "<slicer name=\"{}\" cache=\"SlicerCache{}\" caption=\"{}\" fieldName=\"{}\" linkedPivots=\"{}\" activeItems=\"{}\"/>",
            xml_escape(&sl.name),
            idx + 1,
            xml_escape(&sl.field_name),
            xml_escape(&sl.field_name),
            xml_escape(&linked),
            xml_escape(&active),
        );
    }
    out.push_str("</slicers>");
    out
}

/// Parses OOXML `xl/slicers/slicer*.xml` parts into `PivotSlicerSpec` definitions.
pub fn parse_slicers_xml(xml: &str) -> Vec<PivotSlicerSpec> {
    let Ok(mut reader) = XmlTokenReader::with_max_depth(xml, MAX_XML_DEPTH) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name: "slicer",
                attrs_raw,
                ..
            } => {
                if out.len() >= MAX_SLICERS {
                    break;
                }
                let Some(name) = get_attr_local(attrs_raw, "name").map(xml_unescape) else {
                    continue;
                };
                let field_name = get_attr_local(attrs_raw, "fieldName")
                    .or_else(|| get_attr_local(attrs_raw, "caption"))
                    .map(xml_unescape)
                    .unwrap_or_else(|| name.clone());
                let linked_pivots = get_attr_local(attrs_raw, "linkedPivots")
                    .map(xml_unescape)
                    .map(|s| {
                        s.split(',')
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let active_items = get_attr_local(attrs_raw, "activeItems")
                    .map(xml_unescape)
                    .and_then(|s| {
                        let items: BTreeSet<String> = s
                            .split(',')
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned)
                            .collect();
                        if items.is_empty() {
                            None
                        } else {
                            Some(items)
                        }
                    });
                out.push(PivotSlicerSpec {
                    name,
                    field_name,
                    active_items,
                    linked_pivots,
                });
            }
            _ => {}
        }
    }
    out
}

/// Emits standard OOXML chart, pivot table, and slicer parts into `parts` for programmatic
/// `EditorMetadata` definitions when those parts are not already present in the archive.
pub fn emit_standard_charts_pivots_slicers(
    parts: &mut BTreeMap<String, Vec<u8>>,
    meta: &EditorMetadata,
    sheets: &[SparseSheet],
) {
    // 1. Charts -> xl/charts/chart{N}.xml + xl/drawings/drawing{N}.xml + worksheet <drawing r:id="..."/>
    let has_existing_charts = parts.keys().any(|k| k.starts_with("xl/charts/chart"));
    if !meta.charts.is_empty() && !has_existing_charts {
        let mut chart_num = 1usize;
        let mut drawing_num = 1usize;
        for chart in meta.charts.values() {
            let s_idx = chart.anchor_sheet.0 as usize;
            let Some(ws_num) = sheets
                .iter()
                .take(s_idx + 1)
                .filter(|s| s.kind == SheetKind::Worksheet)
                .count()
                .checked_sub(0)
                .filter(|&n| n > 0)
            else {
                continue;
            };
            let chart_path = format!("xl/charts/chart{}.xml", chart_num);
            let drawing_path = format!("xl/drawings/drawing{}.xml", drawing_num);
            let drawing_rels = format!("xl/drawings/_rels/drawing{}.xml.rels", drawing_num);
            let ws_path = format!("xl/worksheets/sheet{}.xml", ws_num);
            let ws_rels = format!("xl/worksheets/_rels/sheet{}.xml.rels", ws_num);

            let ooxml_chart = chart_spec_to_ooxml(chart, sheets);
            let chart_xml = write_chart_space_xml(&ooxml_chart);
            parts.insert(chart_path.clone(), chart_xml.into_bytes());
            ensure_content_type_override(
                parts,
                &format!("/{}", chart_path),
                "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
            );

            let chart_rid = add_part_relationship(
                parts,
                &drawing_rels,
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart",
                &format!("../charts/chart{}.xml", chart_num),
            );
            let r = chart.anchor_rect;
            let drawing_xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<xdr:twoCellAnchor>\
<xdr:from><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
<xdr:to><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{}\" name=\"{}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
<xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
<c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{}\"/>\
</a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>",
                r.min_col.saturating_sub(1),
                r.min_row.saturating_sub(1),
                r.max_col,
                r.max_row,
                chart_num + 1,
                xml_escape(&chart.id),
                chart_rid,
            );
            parts.insert(drawing_path.clone(), drawing_xml.into_bytes());
            ensure_content_type_override(
                parts,
                &format!("/{}", drawing_path),
                "application/vnd.openxmlformats-officedocument.drawing+xml",
            );

            let dr_rid = add_part_relationship(
                parts,
                &ws_rels,
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing",
                &format!("../drawings/drawing{}.xml", drawing_num),
            );
            if let Some(ws_bytes) = parts.get_mut(&ws_path) {
                if let Ok(ws_str) = std::str::from_utf8(ws_bytes) {
                    let mut patched = ws_str.to_owned();
                    ensure_worksheet_r_xmlns(&mut patched);
                    let tag = format!("<drawing r:id=\"{}\"/>", dr_rid);
                    let ins = patched
                        .find("<tableParts")
                        .or_else(|| patched.find("<extLst"))
                        .or_else(|| patched.rfind("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &tag);
                    *ws_bytes = patched.into_bytes();
                }
            }

            chart_num += 1;
            drawing_num += 1;
        }
    }

    // 2. PivotTables -> xl/pivotTables/pivotTable{N}.xml + xl/pivotCache/pivotCacheDefinition{N}.xml
    let has_existing_pivots = parts
        .keys()
        .any(|k| k.starts_with("xl/pivotTables/pivotTable"));
    if !meta.pivot_tables.is_empty() && !has_existing_pivots {
        for (idx, pt) in meta.pivot_tables.values().enumerate() {
            let num = idx + 1;
            let (source_sheet, source_ref) = match &pt.source {
                PivotSource::Range { sheet, rect } => (
                    sheets
                        .get(sheet.0 as usize)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| "Sheet1".to_owned()),
                    *rect,
                ),
                PivotSource::Table { name } => {
                    (name.clone(), CellRect::single(CellAddr { row: 1, col: 1 }))
                }
            };
            let mut field_names: Vec<String> = Vec::new();
            let mut intern_field = |n: &str| -> u32 {
                if let Some(p) = field_names.iter().position(|x| x == n) {
                    p as u32
                } else {
                    field_names.push(n.to_owned());
                    (field_names.len() - 1) as u32
                }
            };
            let row_idxs: Vec<i32> = pt
                .row_fields
                .iter()
                .map(|f| intern_field(&f.field_name) as i32)
                .collect();
            let col_idxs: Vec<i32> = pt
                .col_fields
                .iter()
                .map(|f| intern_field(&f.field_name) as i32)
                .collect();
            let page_idxs: Vec<u32> = pt
                .filter_fields
                .iter()
                .map(|f| intern_field(&f.field_name))
                .collect();
            let data_fields: Vec<OoxmlPivotDataField> = pt
                .value_fields
                .iter()
                .map(|vf| OoxmlPivotDataField {
                    name: vf.effective_caption(),
                    fld: intern_field(&vf.field_name),
                    subtotal: summary_fn_to_ooxml(vf.summary_fn),
                    num_fmt_id: None,
                    show_data_as: None,
                })
                .collect();

            let mut pivot_fields: Vec<OoxmlPivotField> = (0..field_names.len())
                .map(|_| OoxmlPivotField {
                    axis: None,
                    data_field: false,
                    show_all: false,
                    compact: pt.layout_form == PivotLayoutForm::Compact,
                    outline: pt.layout_form == PivotLayoutForm::Outline,
                    subtotal_top: false,
                    hidden_item_indices: Vec::new(),
                })
                .collect();
            for &ri in &row_idxs {
                if let Some(pf) = pivot_fields.get_mut(ri as usize) {
                    pf.axis = Some(PivotAxisKind::Row);
                }
            }
            for &ci in &col_idxs {
                if let Some(pf) = pivot_fields.get_mut(ci as usize) {
                    pf.axis = Some(PivotAxisKind::Col);
                }
            }
            for &pi in &page_idxs {
                if let Some(pf) = pivot_fields.get_mut(pi as usize) {
                    pf.axis = Some(PivotAxisKind::Page);
                }
            }
            for df in &data_fields {
                if let Some(pf) = pivot_fields.get_mut(df.fld as usize) {
                    pf.data_field = true;
                }
            }

            let cache_def = OoxmlPivotCacheDef {
                record_count: source_ref.max_row.saturating_sub(source_ref.min_row),
                source_sheet,
                source_ref,
                fields: field_names
                    .iter()
                    .map(|n| OoxmlPivotCacheField {
                        name: n.clone(),
                        num_fmt_id: 0,
                        shared_items: Vec::new(),
                    })
                    .collect(),
            };
            let pt_def = OoxmlPivotTableDef {
                name: pt.name.clone(),
                cache_id: num as u32,
                location_ref: CellRect::single(pt.target_top_left),
                first_header_row: 1,
                first_data_row: 2,
                first_data_col: 1,
                row_grand_totals: pt.show_row_grand_totals,
                col_grand_totals: pt.show_col_grand_totals,
                style_name: pt.style_name.clone(),
                show_row_headers: true,
                show_col_headers: true,
                show_row_stripes: false,
                show_col_stripes: false,
                pivot_fields,
                row_field_indices: row_idxs,
                col_field_indices: col_idxs,
                page_field_indices: page_idxs,
                data_fields,
            };

            let pt_path = format!("xl/pivotTables/pivotTable{}.xml", num);
            let pt_rels = format!("xl/pivotTables/_rels/pivotTable{}.xml.rels", num);
            let cache_path = format!("xl/pivotCache/pivotCacheDefinition{}.xml", num);
            parts.insert(pt_path.clone(), write_pivot_table_xml(&pt_def).into_bytes());
            parts.insert(
                cache_path.clone(),
                write_pivot_cache_def_xml(&cache_def).into_bytes(),
            );
            add_part_relationship(
                parts,
                &pt_rels,
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotCacheDefinition",
                &format!("../pivotCache/pivotCacheDefinition{}.xml", num),
            );
            ensure_content_type_override(
                parts,
                &format!("/{}", pt_path),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml",
            );
            ensure_content_type_override(
                parts,
                &format!("/{}", cache_path),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml",
            );

            let ws_num = sheets
                .iter()
                .take(pt.target_sheet.0 as usize + 1)
                .filter(|s| s.kind == SheetKind::Worksheet)
                .count();
            if ws_num > 0 {
                let ws_rels = format!("xl/worksheets/_rels/sheet{}.xml.rels", ws_num);
                add_part_relationship(
                    parts,
                    &ws_rels,
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable",
                    &format!("../pivotTables/pivotTable{}.xml", num),
                );
            }
        }
    }

    // 3. Slicers -> xl/slicers/slicer1.xml
    let has_existing_slicers = parts.keys().any(|k| k.starts_with("xl/slicers/slicer"));
    if !meta.pivot_slicers.is_empty() && !has_existing_slicers {
        let slicers: Vec<&PivotSlicerSpec> = meta.pivot_slicers.values().collect();
        let slicer_xml = serialize_slicers_xml(&slicers);
        let slicer_path = "xl/slicers/slicer1.xml";
        parts.insert(slicer_path.to_owned(), slicer_xml.into_bytes());
        ensure_content_type_override(
            parts,
            "/xl/slicers/slicer1.xml",
            "application/vnd.ms-excel.slicer+xml",
        );
    }
}

/// Restores `PivotTableSpec` definitions from standard `xl/pivotTables/pivotTable*.xml` +
/// `xl/pivotCache/pivotCacheDefinition*.xml` parts if present.
pub fn parse_standard_pivot_tables(
    parts: &BTreeMap<String, Vec<u8>>,
    sheets: &[SparseSheet],
) -> BTreeMap<String, PivotTableSpec> {
    let mut out = BTreeMap::new();
    for (path, bytes) in parts {
        if !path.starts_with("xl/pivotTables/pivotTable") || !path.ends_with(".xml") {
            continue;
        }
        let Ok(pt_xml) = std::str::from_utf8(bytes) else {
            continue;
        };
        let Ok(pt_def) = parse_pivot_table_xml(pt_xml) else {
            continue;
        };
        let cache_path = format!(
            "xl/pivotCache/pivotCacheDefinition{}.xml",
            pt_def.cache_id.max(1)
        );
        let cache_opt = parts
            .get(&cache_path)
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|xml| parse_pivot_cache_def_xml(xml).ok());

        let (source, field_names) = match cache_opt {
            Some(cd) => {
                let src_sid = sheets
                    .iter()
                    .position(|s| s.name.eq_ignore_ascii_case(&cd.source_sheet))
                    .map(|i| SheetId(i as u16))
                    .unwrap_or(SheetId(0));
                let names: Vec<String> = cd.fields.into_iter().map(|f| f.name).collect();
                (
                    PivotSource::Range {
                        sheet: src_sid,
                        rect: cd.source_ref,
                    },
                    names,
                )
            }
            None => (
                PivotSource::Range {
                    sheet: SheetId(0),
                    rect: CellRect::single(CellAddr { row: 1, col: 1 }),
                },
                Vec::new(),
            ),
        };

        let mut spec = PivotTableSpec::new(
            pt_def.name.clone(),
            source,
            SheetId(0),
            CellAddr {
                row: pt_def.location_ref.min_row,
                col: pt_def.location_ref.min_col,
            },
        );
        spec.show_row_grand_totals = pt_def.row_grand_totals;
        spec.show_col_grand_totals = pt_def.col_grand_totals;
        spec.style_name = pt_def.style_name;
        for &ri in &pt_def.row_field_indices {
            if ri >= 0 {
                if let Some(fname) = field_names.get(ri as usize) {
                    spec.row_fields.push(PivotAxisField::new(fname.clone()));
                }
            }
        }
        for &ci in &pt_def.col_field_indices {
            if ci >= 0 {
                if let Some(fname) = field_names.get(ci as usize) {
                    spec.col_fields.push(PivotAxisField::new(fname.clone()));
                }
            }
        }
        for df in &pt_def.data_fields {
            if let Some(fname) = field_names.get(df.fld as usize) {
                let mut vf =
                    PivotValueField::new(fname.clone(), ooxml_subtotal_to_summary_fn(df.subtotal));
                if !df.name.is_empty() {
                    vf.caption = Some(df.name.clone());
                }
                spec.value_fields.push(vf);
            }
        }
        out.insert(spec.name.clone(), spec);
    }
    out
}

/// Restores `SheetPrintLayoutSpec` from worksheet `<rowBreaks>`/`<colBreaks>` and `_xlnm.Print_Area` / `_xlnm.Print_Titles`.
pub fn parse_print_layout_from_sheet(
    ws_xml: &str,
    sid: SheetId,
    defined_names: &[xlsx6_grid::DefinedNameRecord],
) -> Option<SheetPrintLayoutSpec> {
    let (manual_row_breaks, manual_col_breaks) = parse_row_col_breaks_xml(ws_xml);
    let mut print_area = None;
    for rec in defined_names {
        if rec.local_sheet_id == Some(sid.0) && rec.name.eq_ignore_ascii_case("_xlnm.Print_Area") {
            let target = rec.formula.trim().trim_start_matches('=');
            let range_part = match target.find('!') {
                Some(b) => &target[b + 1..],
                None => target,
            };
            let clean = range_part.replace('$', "");
            if let Ok(r) = CellRect::from_a1_range(clean.trim()) {
                print_area = Some(r);
            }
        }
    }
    if print_area.is_none() && manual_row_breaks.is_empty() && manual_col_breaks.is_empty() {
        return None;
    }
    Some(SheetPrintLayoutSpec {
        print_area,
        repeat_rows: None,
        repeat_cols: None,
        manual_row_breaks,
        manual_col_breaks,
    })
}

fn parse_chart_formula_ref(formula: &str, sheets: &[SparseSheet]) -> Option<(SheetId, CellRect)> {
    let trimmed = formula.trim().trim_start_matches('=');
    let (sheet_part, range_part) = match trimmed.rfind('!') {
        Some(bang) => (&trimmed[..bang], &trimmed[bang + 1..]),
        None => ("", trimmed),
    };
    let unquoted = sheet_part
        .trim()
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .map(|s| s.replace("''", "'"))
        .unwrap_or_else(|| sheet_part.trim().to_owned());
    let sid = if unquoted.is_empty() {
        SheetId(0)
    } else {
        sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(&unquoted))
            .map(|i| SheetId(i as u16))
            .unwrap_or(SheetId(0))
    };
    let clean = range_part.replace('$', "");
    let rect = CellRect::from_a1_range(clean.trim())
        .or_else(|_| CellAddr::from_a1(clean.trim()).map(CellRect::single))
        .ok()?;
    Some((sid, rect))
}

/// Parses standard DrawingML chart parts (`xl/charts/chart*.xml`) into `ChartSpec` entries.
pub fn parse_standard_charts(
    parts: &BTreeMap<String, Vec<u8>>,
    sheets: &[SparseSheet],
) -> BTreeMap<String, ChartSpec> {
    const MAX_CHARTS: usize = 256;
    let mut out = BTreeMap::new();
    for (path, bytes) in parts {
        if out.len() >= MAX_CHARTS {
            break;
        }
        let lower = path.to_ascii_lowercase();
        if !lower.starts_with("xl/charts/chart") || !lower.ends_with(".xml") {
            continue;
        }
        let Ok(xml) = std::str::from_utf8(bytes) else {
            continue;
        };
        let Ok(space) = parse_chart_space_xml(xml) else {
            continue;
        };
        let Some(plot) = space.plots.first() else {
            continue;
        };
        let stem = path
            .rsplit('/')
            .next()
            .unwrap_or("chart")
            .trim_end_matches(".xml")
            .to_owned();
        let kind = ChartKind::from_ooxml_plot_kind(plot.kind);
        let legend = match space.legend_pos.as_deref() {
            Some("r") | Some("tr") => LegendPlacement::Right,
            Some("b") => LegendPlacement::Bottom,
            Some("t") => LegendPlacement::Top,
            Some("l") => LegendPlacement::Left,
            _ => LegendPlacement::None,
        };
        let mut x_axis = ChartAxisSpec::default();
        let mut y_axis = ChartAxisSpec::default();
        for ax in &space.axes {
            let target = if ax.is_value_axis {
                &mut y_axis
            } else {
                &mut x_axis
            };
            target.title = ax.title.clone();
            target.min_override = ax.min;
            target.max_override = ax.max;
            target.major_unit_override = ax.major_unit;
            target.show_major_gridlines = ax.show_major_gridlines;
            target.num_fmt = ax.num_fmt.clone();
        }
        let mut series = Vec::new();
        let mut anchor_sheet = SheetId(0);
        for (i, ser) in plot.series.iter().enumerate() {
            let values_range = ser
                .val_formula
                .as_deref()
                .and_then(|f| parse_chart_formula_ref(f, sheets))
                .unwrap_or((SheetId(0), CellRect::single(CellAddr { row: 1, col: 1 })));
            if i == 0 {
                anchor_sheet = values_range.0;
            }
            let categories_range = ser
                .cat_formula
                .as_deref()
                .and_then(|f| parse_chart_formula_ref(f, sheets));
            let x_values_range = ser
                .x_val_formula
                .as_deref()
                .and_then(|f| parse_chart_formula_ref(f, sheets));
            let name = ser
                .title_literal
                .clone()
                .or_else(|| ser.title_formula.clone())
                .unwrap_or_else(|| format!("Series {}", i + 1));
            series.push(ChartSeriesSpec {
                name,
                categories_range,
                values_range,
                x_values_range,
                color: None,
                show_data_labels: ser.show_data_labels,
                trendline: None,
            });
        }
        let spec = ChartSpec {
            id: stem.clone(),
            title: space.title,
            kind,
            anchor_sheet,
            anchor_rect: CellRect {
                min_row: 2,
                max_row: 16,
                min_col: 2,
                max_col: 9,
            },
            width_px: 480.0,
            height_px: 300.0,
            x_axis,
            y_axis,
            legend,
            series,
        };
        out.insert(stem, spec);
    }
    out
}
