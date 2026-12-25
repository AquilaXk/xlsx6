use crate::cf::{DxfId, IconSetKind};
use crate::coord::CellRect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateGroupingLevel {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
}

impl DateGroupingLevel {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "year" => Some(DateGroupingLevel::Year),
            "month" => Some(DateGroupingLevel::Month),
            "day" => Some(DateGroupingLevel::Day),
            "hour" => Some(DateGroupingLevel::Hour),
            "minute" => Some(DateGroupingLevel::Minute),
            "second" => Some(DateGroupingLevel::Second),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            DateGroupingLevel::Year => "year",
            DateGroupingLevel::Month => "month",
            DateGroupingLevel::Day => "day",
            DateGroupingLevel::Hour => "hour",
            DateGroupingLevel::Minute => "minute",
            DateGroupingLevel::Second => "second",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateGroupItem {
    pub grouping: DateGroupingLevel,
    pub year: i32,
    pub month: Option<u32>,
    pub day: Option<u32>,
    pub hour: Option<u32>,
    pub minute: Option<u32>,
    pub second: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscreteFilters {
    pub blank: bool,
    pub values: Vec<String>,
    pub date_groups: Vec<DateGroupItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CustomFilterOp {
    Equal,
    NotEqual,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
}

impl CustomFilterOp {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "equal" => Some(CustomFilterOp::Equal),
            "notEqual" => Some(CustomFilterOp::NotEqual),
            "greaterThan" => Some(CustomFilterOp::GreaterThan),
            "greaterThanOrEqual" => Some(CustomFilterOp::GreaterThanOrEqual),
            "lessThan" => Some(CustomFilterOp::LessThan),
            "lessThanOrEqual" => Some(CustomFilterOp::LessThanOrEqual),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            CustomFilterOp::Equal => "equal",
            CustomFilterOp::NotEqual => "notEqual",
            CustomFilterOp::GreaterThan => "greaterThan",
            CustomFilterOp::GreaterThanOrEqual => "greaterThanOrEqual",
            CustomFilterOp::LessThan => "lessThan",
            CustomFilterOp::LessThanOrEqual => "lessThanOrEqual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFilterClause {
    pub operator: CustomFilterOp,
    pub val: String,
}

impl CustomFilterClause {
    pub fn new(operator: CustomFilterOp, val: impl Into<String>) -> Self {
        Self {
            operator,
            val: val.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFiltersSpec {
    pub and_join: bool,
    pub clauses: Vec<CustomFilterClause>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicFilterType {
    Null,
    AboveAverage,
    BelowAverage,
    Today,
    Yesterday,
    Tomorrow,
    ThisWeek,
    LastWeek,
    NextWeek,
    ThisMonth,
    LastMonth,
    NextMonth,
    ThisQuarter,
    LastQuarter,
    NextQuarter,
    ThisYear,
    LastYear,
    NextYear,
    YearToDate,
    Q1,
    Q2,
    Q3,
    Q4,
    M1,
    M2,
    M3,
    M4,
    M5,
    M6,
    M7,
    M8,
    M9,
    M10,
    M11,
    M12,
}

impl DynamicFilterType {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "null" => Some(DynamicFilterType::Null),
            "aboveAverage" => Some(DynamicFilterType::AboveAverage),
            "belowAverage" => Some(DynamicFilterType::BelowAverage),
            "today" => Some(DynamicFilterType::Today),
            "yesterday" => Some(DynamicFilterType::Yesterday),
            "tomorrow" => Some(DynamicFilterType::Tomorrow),
            "thisWeek" => Some(DynamicFilterType::ThisWeek),
            "lastWeek" => Some(DynamicFilterType::LastWeek),
            "nextWeek" => Some(DynamicFilterType::NextWeek),
            "thisMonth" => Some(DynamicFilterType::ThisMonth),
            "lastMonth" => Some(DynamicFilterType::LastMonth),
            "nextMonth" => Some(DynamicFilterType::NextMonth),
            "thisQuarter" => Some(DynamicFilterType::ThisQuarter),
            "lastQuarter" => Some(DynamicFilterType::LastQuarter),
            "nextQuarter" => Some(DynamicFilterType::NextQuarter),
            "thisYear" => Some(DynamicFilterType::ThisYear),
            "lastYear" => Some(DynamicFilterType::LastYear),
            "nextYear" => Some(DynamicFilterType::NextYear),
            "yearToDate" => Some(DynamicFilterType::YearToDate),
            "Q1" => Some(DynamicFilterType::Q1),
            "Q2" => Some(DynamicFilterType::Q2),
            "Q3" => Some(DynamicFilterType::Q3),
            "Q4" => Some(DynamicFilterType::Q4),
            "M1" => Some(DynamicFilterType::M1),
            "M2" => Some(DynamicFilterType::M2),
            "M3" => Some(DynamicFilterType::M3),
            "M4" => Some(DynamicFilterType::M4),
            "M5" => Some(DynamicFilterType::M5),
            "M6" => Some(DynamicFilterType::M6),
            "M7" => Some(DynamicFilterType::M7),
            "M8" => Some(DynamicFilterType::M8),
            "M9" => Some(DynamicFilterType::M9),
            "M10" => Some(DynamicFilterType::M10),
            "M11" => Some(DynamicFilterType::M11),
            "M12" => Some(DynamicFilterType::M12),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            DynamicFilterType::Null => "null",
            DynamicFilterType::AboveAverage => "aboveAverage",
            DynamicFilterType::BelowAverage => "belowAverage",
            DynamicFilterType::Today => "today",
            DynamicFilterType::Yesterday => "yesterday",
            DynamicFilterType::Tomorrow => "tomorrow",
            DynamicFilterType::ThisWeek => "thisWeek",
            DynamicFilterType::LastWeek => "lastWeek",
            DynamicFilterType::NextWeek => "nextWeek",
            DynamicFilterType::ThisMonth => "thisMonth",
            DynamicFilterType::LastMonth => "lastMonth",
            DynamicFilterType::NextMonth => "nextMonth",
            DynamicFilterType::ThisQuarter => "thisQuarter",
            DynamicFilterType::LastQuarter => "lastQuarter",
            DynamicFilterType::NextQuarter => "nextQuarter",
            DynamicFilterType::ThisYear => "thisYear",
            DynamicFilterType::LastYear => "lastYear",
            DynamicFilterType::NextYear => "nextYear",
            DynamicFilterType::YearToDate => "yearToDate",
            DynamicFilterType::Q1 => "Q1",
            DynamicFilterType::Q2 => "Q2",
            DynamicFilterType::Q3 => "Q3",
            DynamicFilterType::Q4 => "Q4",
            DynamicFilterType::M1 => "M1",
            DynamicFilterType::M2 => "M2",
            DynamicFilterType::M3 => "M3",
            DynamicFilterType::M4 => "M4",
            DynamicFilterType::M5 => "M5",
            DynamicFilterType::M6 => "M6",
            DynamicFilterType::M7 => "M7",
            DynamicFilterType::M8 => "M8",
            DynamicFilterType::M9 => "M9",
            DynamicFilterType::M10 => "M10",
            DynamicFilterType::M11 => "M11",
            DynamicFilterType::M12 => "M12",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicFilterSpec {
    pub kind: DynamicFilterType,
    pub val: Option<f64>,
    pub max_val: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Top10FilterSpec {
    pub top: bool,
    pub percent: bool,
    pub val: f64,
    pub filter_val: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorFilterSpec {
    pub dxf_id: Option<DxfId>,
    pub cell_color: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FilterColumnPredicate {
    Values(DiscreteFilters),
    Custom(CustomFiltersSpec),
    Dynamic(DynamicFilterSpec),
    Top10(Top10FilterSpec),
    Color(ColorFilterSpec),
    Icon {
        icon_set: IconSetKind,
        icon_id: Option<u8>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FilterColumnSpec {
    pub col_id: u16,
    pub hidden_button: bool,
    pub show_button: bool,
    pub predicate: Option<FilterColumnPredicate>,
}

impl FilterColumnSpec {
    pub fn new(col_id: u16, predicate: FilterColumnPredicate) -> Self {
        Self {
            col_id,
            hidden_button: false,
            show_button: true,
            predicate: Some(predicate),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortByKind {
    Value,
    CellColor,
    FontColor,
    Icon,
}

impl SortByKind {
    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "cellColor" => SortByKind::CellColor,
            "fontColor" => SortByKind::FontColor,
            "icon" => SortByKind::Icon,
            _ => SortByKind::Value,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            SortByKind::Value => "value",
            SortByKind::CellColor => "cellColor",
            SortByKind::FontColor => "fontColor",
            SortByKind::Icon => "icon",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortConditionSpec {
    pub range: CellRect,
    pub descending: bool,
    pub sort_by: SortByKind,
    pub dxf_id: Option<DxfId>,
    pub icon_set: Option<IconSetKind>,
    pub icon_id: Option<u8>,
    pub custom_list: Option<String>,
}

impl SortConditionSpec {
    pub fn by_value(range: CellRect, descending: bool) -> Self {
        Self {
            range,
            descending,
            sort_by: SortByKind::Value,
            dxf_id: None,
            icon_set: None,
            icon_id: None,
            custom_list: None,
        }
    }

    pub fn by_cell_color(range: CellRect, dxf_id: DxfId, descending: bool) -> Self {
        Self {
            range,
            descending,
            sort_by: SortByKind::CellColor,
            dxf_id: Some(dxf_id),
            icon_set: None,
            icon_id: None,
            custom_list: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortStateSpec {
    pub range: CellRect,
    pub case_sensitive: bool,
    pub column_sort: bool,
    pub conditions: Vec<SortConditionSpec>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AutoFilterSpec {
    pub range: CellRect,
    pub filter_mode: bool,
    pub columns: Vec<FilterColumnSpec>,
    pub sort_state: Option<SortStateSpec>,
    pub uid: Option<String>,
}

impl AutoFilterSpec {
    pub fn new(range: CellRect) -> Self {
        Self {
            range,
            filter_mode: false,
            columns: Vec::new(),
            sort_state: None,
            uid: None,
        }
    }

    pub fn has_active_predicates(&self) -> bool {
        self.columns.iter().any(|c| c.predicate.is_some())
    }
}
