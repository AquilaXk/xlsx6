//! Complete ECMA-376 OOXML PivotTable & PivotCache bidirectional XML codec:
//! - `xl/pivotTables/pivotTable*.xml` (`pivotTableDefinition`)
//! - `xl/pivotCache/pivotCacheDefinition*.xml` (`pivotCacheDefinition`)
//! - `xl/pivotCache/pivotCacheRecords*.xml` (`pivotCacheRecords`)
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::fmt::Write;

use xlsx6_grid::CellRect;

use crate::xml_reader::{get_attr_local, XmlEvent, XmlTokenReader};
use crate::{xml_escape, xml_unescape, OoxmlError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PivotAxisKind {
    Row,
    Col,
    Page,
    Values,
}

impl PivotAxisKind {
    pub fn as_ooxml(self) -> &'static str {
        match self {
            PivotAxisKind::Row => "axisRow",
            PivotAxisKind::Col => "axisCol",
            PivotAxisKind::Page => "axisPage",
            PivotAxisKind::Values => "axisValues",
        }
    }

    pub fn from_ooxml(s: &str) -> Option<Self> {
        match s {
            "axisRow" => Some(Self::Row),
            "axisCol" => Some(Self::Col),
            "axisPage" => Some(Self::Page),
            "axisValues" => Some(Self::Values),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PivotSubtotalKind {
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNums,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl PivotSubtotalKind {
    pub fn as_ooxml(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Count => "count",
            Self::Average => "average",
            Self::Max => "max",
            Self::Min => "min",
            Self::Product => "product",
            Self::CountNums => "countNums",
            Self::StdDev => "stdDev",
            Self::StdDevP => "stdDevp",
            Self::Var => "var",
            Self::VarP => "varp",
        }
    }

    pub fn from_ooxml(s: &str) -> Self {
        match s {
            "count" => Self::Count,
            "average" => Self::Average,
            "max" => Self::Max,
            "min" => Self::Min,
            "product" => Self::Product,
            "countNums" => Self::CountNums,
            "stdDev" => Self::StdDev,
            "stdDevp" => Self::StdDevP,
            "var" => Self::Var,
            "varp" => Self::VarP,
            _ => Self::Sum,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlPivotField {
    pub axis: Option<PivotAxisKind>,
    pub data_field: bool,
    pub show_all: bool,
    pub compact: bool,
    pub outline: bool,
    pub subtotal_top: bool,
    pub hidden_item_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlPivotDataField {
    pub name: String,
    pub fld: u32,
    pub subtotal: PivotSubtotalKind,
    pub num_fmt_id: Option<u32>,
    pub show_data_as: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlPivotTableDef {
    pub name: String,
    pub cache_id: u32,
    pub location_ref: CellRect,
    pub first_header_row: u32,
    pub first_data_row: u32,
    pub first_data_col: u32,
    pub row_grand_totals: bool,
    pub col_grand_totals: bool,
    pub style_name: String,
    pub show_row_headers: bool,
    pub show_col_headers: bool,
    pub show_row_stripes: bool,
    pub show_col_stripes: bool,
    pub pivot_fields: Vec<OoxmlPivotField>,
    pub row_field_indices: Vec<i32>,
    pub col_field_indices: Vec<i32>,
    pub page_field_indices: Vec<u32>,
    pub data_fields: Vec<OoxmlPivotDataField>,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PivotCacheItem {
    Missing,
    Number(f64),
    String(String),
    Bool(bool),
    DateTime(String),
    Error(String),
    SharedIndex(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlPivotCacheField {
    pub name: String,
    pub num_fmt_id: u32,
    pub shared_items: Vec<PivotCacheItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OoxmlPivotCacheDef {
    pub record_count: u32,
    pub source_sheet: String,
    pub source_ref: CellRect,
    pub fields: Vec<OoxmlPivotCacheField>,
}

/// Parses an OOXML `xl/pivotTables/pivotTable*.xml` part.
pub fn parse_pivot_table_xml(xml: &str) -> Result<OoxmlPivotTableDef, OoxmlError> {
    let mut reader = XmlTokenReader::new(xml)?;
    let mut def = OoxmlPivotTableDef {
        name: "PivotTable1".to_owned(),
        cache_id: 1,
        location_ref: CellRect {
            min_row: 1,
            min_col: 1,
            max_row: 10,
            max_col: 4,
        },
        first_header_row: 1,
        first_data_row: 2,
        first_data_col: 1,
        row_grand_totals: true,
        col_grand_totals: true,
        style_name: "PivotStyleMedium9".to_owned(),
        show_row_headers: true,
        show_col_headers: true,
        show_row_stripes: false,
        show_col_stripes: false,
        pivot_fields: Vec::new(),
        row_field_indices: Vec::new(),
        col_field_indices: Vec::new(),
        page_field_indices: Vec::new(),
        data_fields: Vec::new(),
    };

    let mut section = "";
    let mut cur_pf: Option<OoxmlPivotField> = None;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "pivotTableDefinition" => {
                    if let Some(n) = get_attr_local(attrs_raw, "name") {
                        def.name = xml_unescape(n);
                    }
                    if let Some(cid) =
                        get_attr_local(attrs_raw, "cacheId").and_then(|s| s.parse().ok())
                    {
                        def.cache_id = cid;
                    }
                    if let Some(v) = get_attr_local(attrs_raw, "rowGrandTotals") {
                        def.row_grand_totals = v != "0" && v != "false";
                    }
                    if let Some(v) = get_attr_local(attrs_raw, "colGrandTotals") {
                        def.col_grand_totals = v != "0" && v != "false";
                    }
                }
                "location" => {
                    if let Some(r) = get_attr_local(attrs_raw, "ref") {
                        if let Ok(rect) = CellRect::from_a1_range(r) {
                            def.location_ref = rect;
                        }
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "firstHeaderRow").and_then(|s| s.parse().ok())
                    {
                        def.first_header_row = v;
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "firstDataRow").and_then(|s| s.parse().ok())
                    {
                        def.first_data_row = v;
                    }
                    if let Some(v) =
                        get_attr_local(attrs_raw, "firstDataCol").and_then(|s| s.parse().ok())
                    {
                        def.first_data_col = v;
                    }
                }
                "pivotField" => {
                    let pf = OoxmlPivotField {
                        axis: get_attr_local(attrs_raw, "axis").and_then(PivotAxisKind::from_ooxml),
                        data_field: get_attr_local(attrs_raw, "dataField")
                            .map(|v| v == "1" || v == "true")
                            .unwrap_or(false),
                        show_all: get_attr_local(attrs_raw, "showAll")
                            .map(|v| v != "0" && v != "false")
                            .unwrap_or(true),
                        compact: get_attr_local(attrs_raw, "compact")
                            .map(|v| v != "0" && v != "false")
                            .unwrap_or(true),
                        outline: get_attr_local(attrs_raw, "outline")
                            .map(|v| v != "0" && v != "false")
                            .unwrap_or(true),
                        subtotal_top: get_attr_local(attrs_raw, "subtotalTop")
                            .map(|v| v != "0" && v != "false")
                            .unwrap_or(true),
                        hidden_item_indices: Vec::new(),
                    };
                    if self_closing {
                        def.pivot_fields.push(pf);
                    } else {
                        cur_pf = Some(pf);
                    }
                }
                "item" => {
                    if let Some(ref mut pf) = cur_pf {
                        let hidden = get_attr_local(attrs_raw, "h")
                            .map(|v| v == "1" || v == "true")
                            .unwrap_or(false);
                        if hidden {
                            if let Some(x) =
                                get_attr_local(attrs_raw, "x").and_then(|s| s.parse::<u32>().ok())
                            {
                                pf.hidden_item_indices.push(x);
                            }
                        }
                    }
                }
                "rowFields" => section = "rowFields",
                "colFields" => section = "colFields",
                "pageFields" => section = "pageFields",
                "field" => {
                    if let Some(x) =
                        get_attr_local(attrs_raw, "x").and_then(|s| s.parse::<i32>().ok())
                    {
                        if section == "rowFields" {
                            def.row_field_indices.push(x);
                        } else if section == "colFields" {
                            def.col_field_indices.push(x);
                        }
                    }
                }
                "pageField" => {
                    if let Some(fld) =
                        get_attr_local(attrs_raw, "fld").and_then(|s| s.parse::<u32>().ok())
                    {
                        def.page_field_indices.push(fld);
                    }
                }
                "dataField" => {
                    let name = get_attr_local(attrs_raw, "name")
                        .map(xml_unescape)
                        .unwrap_or_else(|| "Value".to_owned());
                    let fld = get_attr_local(attrs_raw, "fld")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    let subtotal = get_attr_local(attrs_raw, "subtotal")
                        .map(PivotSubtotalKind::from_ooxml)
                        .unwrap_or(PivotSubtotalKind::Sum);
                    let num_fmt_id =
                        get_attr_local(attrs_raw, "numFmtId").and_then(|s| s.parse().ok());
                    let show_data_as =
                        get_attr_local(attrs_raw, "showDataAs").map(|s| s.to_owned());
                    def.data_fields.push(OoxmlPivotDataField {
                        name,
                        fld,
                        subtotal,
                        num_fmt_id,
                        show_data_as,
                    });
                }
                "pivotTableStyleInfo" => {
                    if let Some(n) = get_attr_local(attrs_raw, "name") {
                        def.style_name = xml_unescape(n);
                    }
                    if let Some(v) = get_attr_local(attrs_raw, "showRowHeaders") {
                        def.show_row_headers = v != "0" && v != "false";
                    }
                    if let Some(v) = get_attr_local(attrs_raw, "showColHeaders") {
                        def.show_col_headers = v != "0" && v != "false";
                    }
                    if let Some(v) = get_attr_local(attrs_raw, "showRowStripes") {
                        def.show_row_stripes = v == "1" || v == "true";
                    }
                    if let Some(v) = get_attr_local(attrs_raw, "showColStripes") {
                        def.show_col_stripes = v == "1" || v == "true";
                    }
                }
                _ => {}
            },
            XmlEvent::EndElement { local_name, .. } => match local_name {
                "pivotField" => {
                    if let Some(pf) = cur_pf.take() {
                        def.pivot_fields.push(pf);
                    }
                }
                "rowFields" | "colFields" | "pageFields" => section = "",
                _ => {}
            },
            _ => {}
        }
    }
    Ok(def)
}

/// Serializes an `OoxmlPivotTableDef` into compliant ECMA-376 `pivotTableDefinition` XML.
pub fn write_pivot_table_xml(def: &OoxmlPivotTableDef) -> String {
    let mut xml = String::with_capacity(1024);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    let _ = write!(
        xml,
        r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="{}" cacheId="{}" rowGrandTotals="{}" colGrandTotals="{}">"#,
        xml_escape(&def.name),
        def.cache_id,
        u8::from(def.row_grand_totals),
        u8::from(def.col_grand_totals)
    );
    let _ = write!(
        xml,
        r#"<location ref="{}" firstHeaderRow="{}" firstDataRow="{}" firstDataCol="{}"/>"#,
        def.location_ref.to_a1_range(),
        def.first_header_row,
        def.first_data_row,
        def.first_data_col
    );
    let _ = write!(xml, r#"<pivotFields count="{}">"#, def.pivot_fields.len());
    for pf in &def.pivot_fields {
        xml.push_str("<pivotField");
        if let Some(ax) = pf.axis {
            let _ = write!(xml, r#" axis="{}""#, ax.as_ooxml());
        }
        if pf.data_field {
            xml.push_str(r#" dataField="1""#);
        }
        let _ = write!(
            xml,
            r#" showAll="{}" compact="{}" outline="{}" subtotalTop="{}""#,
            u8::from(pf.show_all),
            u8::from(pf.compact),
            u8::from(pf.outline),
            u8::from(pf.subtotal_top)
        );
        if pf.hidden_item_indices.is_empty() {
            xml.push_str("/>");
        } else {
            let _ = write!(xml, r#"><items count="{}">"#, pf.hidden_item_indices.len());
            for &h in &pf.hidden_item_indices {
                let _ = write!(xml, r#"<item x="{}" h="1"/>"#, h);
            }
            xml.push_str("</items></pivotField>");
        }
    }
    xml.push_str("</pivotFields>");
    if !def.row_field_indices.is_empty() {
        let _ = write!(
            xml,
            r#"<rowFields count="{}">"#,
            def.row_field_indices.len()
        );
        for &x in &def.row_field_indices {
            let _ = write!(xml, r#"<field x="{}"/>"#, x);
        }
        xml.push_str("</rowFields>");
    }
    if !def.col_field_indices.is_empty() {
        let _ = write!(
            xml,
            r#"<colFields count="{}">"#,
            def.col_field_indices.len()
        );
        for &x in &def.col_field_indices {
            let _ = write!(xml, r#"<field x="{}"/>"#, x);
        }
        xml.push_str("</colFields>");
    }
    if !def.page_field_indices.is_empty() {
        let _ = write!(
            xml,
            r#"<pageFields count="{}">"#,
            def.page_field_indices.len()
        );
        for &f in &def.page_field_indices {
            let _ = write!(xml, r#"<pageField fld="{}"/>"#, f);
        }
        xml.push_str("</pageFields>");
    }
    if !def.data_fields.is_empty() {
        let _ = write!(xml, r#"<dataFields count="{}">"#, def.data_fields.len());
        for df in &def.data_fields {
            let _ = write!(
                xml,
                r#"<dataField name="{}" fld="{}" subtotal="{}""#,
                xml_escape(&df.name),
                df.fld,
                df.subtotal.as_ooxml()
            );
            if let Some(nf) = df.num_fmt_id {
                let _ = write!(xml, r#" numFmtId="{}""#, nf);
            }
            if let Some(ref sda) = df.show_data_as {
                let _ = write!(xml, r#" showDataAs="{}""#, xml_escape(sda));
            }
            xml.push_str("/>");
        }
        xml.push_str("</dataFields>");
    }
    let _ = write!(
        xml,
        r#"<pivotTableStyleInfo name="{}" showRowHeaders="{}" showColHeaders="{}" showRowStripes="{}" showColStripes="{}"/>"#,
        xml_escape(&def.style_name),
        u8::from(def.show_row_headers),
        u8::from(def.show_col_headers),
        u8::from(def.show_row_stripes),
        u8::from(def.show_col_stripes)
    );
    xml.push_str("</pivotTableDefinition>");
    xml
}

/// Parses `xl/pivotCache/pivotCacheDefinition*.xml`.
pub fn parse_pivot_cache_def_xml(xml: &str) -> Result<OoxmlPivotCacheDef, OoxmlError> {
    let mut reader = XmlTokenReader::new(xml)?;
    let mut def = OoxmlPivotCacheDef {
        record_count: 0,
        source_sheet: "Sheet1".to_owned(),
        source_ref: CellRect {
            min_row: 1,
            min_col: 1,
            max_row: 1,
            max_col: 1,
        },
        fields: Vec::new(),
    };
    let mut cur_field: Option<OoxmlPivotCacheField> = None;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "pivotCacheDefinition" => {
                    if let Some(rc) =
                        get_attr_local(attrs_raw, "recordCount").and_then(|s| s.parse().ok())
                    {
                        def.record_count = rc;
                    }
                }
                "worksheetSource" => {
                    if let Some(sh) = get_attr_local(attrs_raw, "sheet") {
                        def.source_sheet = xml_unescape(sh);
                    }
                    if let Some(r) = get_attr_local(attrs_raw, "ref") {
                        if let Ok(rect) = CellRect::from_a1_range(r) {
                            def.source_ref = rect;
                        }
                    }
                }
                "cacheField" => {
                    let f = OoxmlPivotCacheField {
                        name: get_attr_local(attrs_raw, "name")
                            .map(xml_unescape)
                            .unwrap_or_default(),
                        num_fmt_id: get_attr_local(attrs_raw, "numFmtId")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0),
                        shared_items: Vec::new(),
                    };
                    if self_closing {
                        def.fields.push(f);
                    } else {
                        cur_field = Some(f);
                    }
                }
                "s" | "n" | "b" | "d" | "e" | "m" => {
                    if let Some(ref mut f) = cur_field {
                        f.shared_items
                            .push(parse_cache_item_elem(local_name, attrs_raw));
                    }
                }
                _ => {}
            },
            XmlEvent::EndElement {
                local_name: "cacheField",
                ..
            } => {
                if let Some(f) = cur_field.take() {
                    def.fields.push(f);
                }
            }
            _ => {}
        }
    }
    Ok(def)
}

/// Parses `xl/pivotCache/pivotCacheRecords*.xml` into row-major `Vec<Vec<PivotCacheItem>>`.
pub fn parse_pivot_cache_records_xml(xml: &str) -> Result<Vec<Vec<PivotCacheItem>>, OoxmlError> {
    let mut reader = XmlTokenReader::new(xml)?;
    let mut rows: Vec<Vec<PivotCacheItem>> = Vec::new();
    let mut cur_row: Option<Vec<PivotCacheItem>> = None;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                self_closing,
                ..
            } => match local_name {
                "r" => {
                    if self_closing {
                        rows.push(Vec::new());
                    } else {
                        cur_row = Some(Vec::new());
                    }
                }
                "s" | "n" | "b" | "d" | "e" | "m" | "x" => {
                    if let Some(ref mut row) = cur_row {
                        row.push(parse_cache_item_elem(local_name, attrs_raw));
                    }
                }
                _ => {}
            },
            XmlEvent::EndElement {
                local_name: "r", ..
            } => {
                if let Some(row) = cur_row.take() {
                    rows.push(row);
                }
            }
            _ => {}
        }
    }
    Ok(rows)
}

fn parse_cache_item_elem(local_name: &str, attrs_raw: &str) -> PivotCacheItem {
    let v = get_attr_local(attrs_raw, "v").unwrap_or("");
    match local_name {
        "m" => PivotCacheItem::Missing,
        "n" => PivotCacheItem::Number(v.parse::<f64>().unwrap_or(0.0)),
        "s" => PivotCacheItem::String(xml_unescape(v)),
        "b" => PivotCacheItem::Bool(v == "1" || v.eq_ignore_ascii_case("true")),
        "d" => PivotCacheItem::DateTime(v.to_owned()),
        "e" => PivotCacheItem::Error(xml_unescape(v)),
        "x" => PivotCacheItem::SharedIndex(v.parse::<u32>().unwrap_or(0)),
        _ => PivotCacheItem::Missing,
    }
}

/// Serializes `OoxmlPivotCacheDef` into `pivotCacheDefinition` XML.
pub fn write_pivot_cache_def_xml(def: &OoxmlPivotCacheDef) -> String {
    let mut xml = String::with_capacity(1024);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    let _ = write!(
        xml,
        r#"<pivotCacheDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" recordCount="{}">"#,
        def.record_count
    );
    let _ = write!(
        xml,
        r#"<cacheSource type="worksheet"><worksheetSource ref="{}" sheet="{}"/></cacheSource>"#,
        def.source_ref.to_a1_range(),
        xml_escape(&def.source_sheet)
    );
    let _ = write!(xml, r#"<cacheFields count="{}">"#, def.fields.len());
    for f in &def.fields {
        let _ = write!(
            xml,
            r#"<cacheField name="{}" numFmtId="{}"><sharedItems count="{}">"#,
            xml_escape(&f.name),
            f.num_fmt_id,
            f.shared_items.len()
        );
        for item in &f.shared_items {
            write_cache_item(&mut xml, item);
        }
        xml.push_str("</sharedItems></cacheField>");
    }
    xml.push_str("</cacheFields></pivotCacheDefinition>");
    xml
}

/// Serializes cache record rows into `pivotCacheRecords` XML.
pub fn write_pivot_cache_records_xml(rows: &[Vec<PivotCacheItem>]) -> String {
    let mut xml = String::with_capacity(rows.len() * 64 + 128);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    let _ = write!(
        xml,
        r#"<pivotCacheRecords xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{}">"#,
        rows.len()
    );
    for row in rows {
        xml.push_str("<r>");
        for item in row {
            write_cache_item(&mut xml, item);
        }
        xml.push_str("</r>");
    }
    xml.push_str("</pivotCacheRecords>");
    xml
}

fn write_cache_item(xml: &mut String, item: &PivotCacheItem) {
    match item {
        PivotCacheItem::Missing => xml.push_str("<m/>"),
        PivotCacheItem::Number(n) => {
            let _ = write!(xml, r#"<n v="{}"/>"#, n);
        }
        PivotCacheItem::String(s) => {
            let _ = write!(xml, r#"<s v="{}"/>"#, xml_escape(s));
        }
        PivotCacheItem::Bool(b) => {
            let _ = write!(xml, r#"<b v="{}"/>"#, u8::from(*b));
        }
        PivotCacheItem::DateTime(d) => {
            let _ = write!(xml, r#"<d v="{}"/>"#, xml_escape(d));
        }
        PivotCacheItem::Error(e) => {
            let _ = write!(xml, r#"<e v="{}"/>"#, xml_escape(e));
        }
        PivotCacheItem::SharedIndex(idx) => {
            let _ = write!(xml, r#"<x v="{}"/>"#, idx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pivot_table_and_cache_xml_roundtrip_cleanly() {
        let def = OoxmlPivotTableDef {
            name: "SalesPivot".to_owned(),
            cache_id: 7,
            location_ref: CellRect::new(3, 1, 15, 5).unwrap(),
            first_header_row: 1,
            first_data_row: 2,
            first_data_col: 1,
            row_grand_totals: true,
            col_grand_totals: true,
            style_name: "PivotStyleMedium9".to_owned(),
            show_row_headers: true,
            show_col_headers: true,
            show_row_stripes: true,
            show_col_stripes: false,
            pivot_fields: vec![
                OoxmlPivotField {
                    axis: Some(PivotAxisKind::Row),
                    data_field: false,
                    show_all: true,
                    compact: true,
                    outline: true,
                    subtotal_top: true,
                    hidden_item_indices: vec![2],
                },
                OoxmlPivotField {
                    axis: None,
                    data_field: true,
                    show_all: true,
                    compact: true,
                    outline: true,
                    subtotal_top: true,
                    hidden_item_indices: Vec::new(),
                },
            ],
            row_field_indices: vec![0],
            col_field_indices: vec![-2],
            page_field_indices: Vec::new(),
            data_fields: vec![OoxmlPivotDataField {
                name: "Sum of Revenue".to_owned(),
                fld: 1,
                subtotal: PivotSubtotalKind::Sum,
                num_fmt_id: Some(4),
                show_data_as: None,
            }],
        };

        let xml = write_pivot_table_xml(&def);
        let parsed = parse_pivot_table_xml(&xml).expect("parse pivotTable");
        assert_eq!(parsed, def);

        let cache = OoxmlPivotCacheDef {
            record_count: 2,
            source_sheet: "Data".to_owned(),
            source_ref: CellRect::new(1, 1, 3, 2).unwrap(),
            fields: vec![
                OoxmlPivotCacheField {
                    name: "Region".to_owned(),
                    num_fmt_id: 0,
                    shared_items: vec![
                        PivotCacheItem::String("East".to_owned()),
                        PivotCacheItem::String("West".to_owned()),
                    ],
                },
                OoxmlPivotCacheField {
                    name: "Revenue".to_owned(),
                    num_fmt_id: 4,
                    shared_items: Vec::new(),
                },
            ],
        };
        let cxml = write_pivot_cache_def_xml(&cache);
        let cparsed = parse_pivot_cache_def_xml(&cxml).expect("parse cacheDef");
        assert_eq!(cparsed, cache);

        let rows = vec![
            vec![
                PivotCacheItem::SharedIndex(0),
                PivotCacheItem::Number(1250.5),
            ],
            vec![
                PivotCacheItem::SharedIndex(1),
                PivotCacheItem::Number(980.0),
            ],
        ];
        let rxml = write_pivot_cache_records_xml(&rows);
        let rparsed = parse_pivot_cache_records_xml(&rxml).expect("parse cacheRecords");
        assert_eq!(rparsed, rows);
    }
}
