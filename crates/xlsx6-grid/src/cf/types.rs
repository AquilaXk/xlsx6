use crate::cf::data_bar::{DataBarSpec, ResolvedDataBar};
use crate::cf::dxf::DxfId;
use crate::cf::icon_set::{IconSetSpec, ResolvedCfIcon};
use crate::coord::{CellAddr, CellRect, GridError};
use crate::style::{ColorSpec, Style};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sqref(pub Vec<CellRect>);

impl Sqref {
    pub fn single(rect: CellRect) -> Self {
        Self(vec![rect])
    }

    pub fn from_sqref_str(raw: &str) -> Result<Self, GridError> {
        let mut rects = Vec::new();
        for tok in raw.split_whitespace() {
            let trimmed = tok.trim();
            if trimmed.is_empty() {
                continue;
            }
            rects.push(CellRect::from_a1_range(trimmed)?);
        }
        if rects.is_empty() {
            return Err(CellAddr::from_a1("").unwrap_err());
        }
        Ok(Self(rects))
    }

    pub fn to_sqref_string(&self) -> String {
        let mut out = String::new();
        for (idx, r) in self.0.iter().enumerate() {
            if idx > 0 {
                out.push(' ');
            }
            out.push_str(&r.to_a1_range());
        }
        out
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, addr: CellAddr) -> bool {
        self.0.iter().any(|r| r.contains(addr))
    }

    pub fn bounding_top_left(&self) -> Option<CellAddr> {
        let first = self.0.first()?;
        let mut min_row = first.min_row;
        let mut min_col = first.min_col;
        for r in &self.0[1..] {
            min_row = min_row.min(r.min_row);
            min_col = min_col.min(r.min_col);
        }
        Some(CellAddr {
            row: min_row,
            col: min_col,
        })
    }

    pub fn unique_coords(&self) -> Vec<CellAddr> {
        if self.0.len() == 1 {
            let r = self.0[0];
            let cap = ((r.max_row - r.min_row + 1) as usize)
                .saturating_mul((r.max_col - r.min_col + 1) as usize);
            let mut coords = Vec::with_capacity(cap.min(65_536));
            for row in r.min_row..=r.max_row {
                for col in r.min_col..=r.max_col {
                    coords.push(CellAddr { row, col });
                }
            }
            return coords;
        }
        let mut seen = std::collections::BTreeSet::new();
        for r in &self.0 {
            for row in r.min_row..=r.max_row {
                for col in r.min_col..=r.max_col {
                    seen.insert((row, col));
                }
            }
        }
        seen.into_iter()
            .map(|(row, col)| CellAddr { row, col })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellIsOperator {
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
    Equal,
    NotEqual,
    Between,
    NotBetween,
}

impl CellIsOperator {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "greaterThan" => Some(CellIsOperator::GreaterThan),
            "greaterThanOrEqual" => Some(CellIsOperator::GreaterThanOrEqual),
            "lessThan" => Some(CellIsOperator::LessThan),
            "lessThanOrEqual" => Some(CellIsOperator::LessThanOrEqual),
            "equal" => Some(CellIsOperator::Equal),
            "notEqual" => Some(CellIsOperator::NotEqual),
            "between" => Some(CellIsOperator::Between),
            "notBetween" => Some(CellIsOperator::NotBetween),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            CellIsOperator::GreaterThan => "greaterThan",
            CellIsOperator::GreaterThanOrEqual => "greaterThanOrEqual",
            CellIsOperator::LessThan => "lessThan",
            CellIsOperator::LessThanOrEqual => "lessThanOrEqual",
            CellIsOperator::Equal => "equal",
            CellIsOperator::NotEqual => "notEqual",
            CellIsOperator::Between => "between",
            CellIsOperator::NotBetween => "notBetween",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfTextOperator {
    ContainsText,
    NotContainsText,
    BeginsWith,
    EndsWith,
}

impl CfTextOperator {
    pub fn from_ooxml_type_or_op(s: &str) -> Option<Self> {
        match s {
            "containsText" => Some(CfTextOperator::ContainsText),
            "notContains" | "notContainsText" => Some(CfTextOperator::NotContainsText),
            "beginsWith" => Some(CfTextOperator::BeginsWith),
            "endsWith" => Some(CfTextOperator::EndsWith),
            _ => None,
        }
    }

    pub fn as_ooxml_rule_type(self) -> &'static str {
        match self {
            CfTextOperator::ContainsText => "containsText",
            CfTextOperator::NotContainsText => "notContainsText",
            CfTextOperator::BeginsWith => "beginsWith",
            CfTextOperator::EndsWith => "endsWith",
        }
    }

    pub fn as_ooxml_operator(self) -> &'static str {
        match self {
            CfTextOperator::ContainsText => "containsText",
            CfTextOperator::NotContainsText => "notContains",
            CfTextOperator::BeginsWith => "beginsWith",
            CfTextOperator::EndsWith => "endsWith",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfTimePeriod {
    Today,
    Yesterday,
    Tomorrow,
    Last7Days,
    ThisWeek,
    LastWeek,
    NextWeek,
    ThisMonth,
    LastMonth,
    NextMonth,
}

impl CfTimePeriod {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "today" => Some(CfTimePeriod::Today),
            "yesterday" => Some(CfTimePeriod::Yesterday),
            "tomorrow" => Some(CfTimePeriod::Tomorrow),
            "last7Days" => Some(CfTimePeriod::Last7Days),
            "thisWeek" => Some(CfTimePeriod::ThisWeek),
            "lastWeek" => Some(CfTimePeriod::LastWeek),
            "nextWeek" => Some(CfTimePeriod::NextWeek),
            "thisMonth" => Some(CfTimePeriod::ThisMonth),
            "lastMonth" => Some(CfTimePeriod::LastMonth),
            "nextMonth" => Some(CfTimePeriod::NextMonth),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            CfTimePeriod::Today => "today",
            CfTimePeriod::Yesterday => "yesterday",
            CfTimePeriod::Tomorrow => "tomorrow",
            CfTimePeriod::Last7Days => "last7Days",
            CfTimePeriod::ThisWeek => "thisWeek",
            CfTimePeriod::LastWeek => "lastWeek",
            CfTimePeriod::NextWeek => "nextWeek",
            CfTimePeriod::ThisMonth => "thisMonth",
            CfTimePeriod::LastMonth => "lastMonth",
            CfTimePeriod::NextMonth => "nextMonth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfvoType {
    Min,
    Max,
    AutoMin,
    AutoMax,
    Num,
    Percent,
    Percentile,
    Formula,
}

impl CfvoType {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "min" => Some(CfvoType::Min),
            "max" => Some(CfvoType::Max),
            "autoMin" => Some(CfvoType::AutoMin),
            "autoMax" => Some(CfvoType::AutoMax),
            "num" => Some(CfvoType::Num),
            "percent" => Some(CfvoType::Percent),
            "percentile" => Some(CfvoType::Percentile),
            "formula" => Some(CfvoType::Formula),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            CfvoType::Min => "min",
            CfvoType::Max => "max",
            CfvoType::AutoMin => "autoMin",
            CfvoType::AutoMax => "autoMax",
            CfvoType::Num => "num",
            CfvoType::Percent => "percent",
            CfvoType::Percentile => "percentile",
            CfvoType::Formula => "formula",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cfvo {
    pub kind: CfvoType,
    pub val: Option<String>,
    pub gte: bool,
}

impl Cfvo {
    pub fn new(kind: CfvoType, val: Option<impl Into<String>>) -> Self {
        Self {
            kind,
            val: val.map(|v| v.into()),
            gte: true,
        }
    }

    pub fn min() -> Self {
        Self {
            kind: CfvoType::Min,
            val: None,
            gte: true,
        }
    }

    pub fn max() -> Self {
        Self {
            kind: CfvoType::Max,
            val: None,
            gte: true,
        }
    }

    pub fn num(v: impl Into<String>) -> Self {
        Self {
            kind: CfvoType::Num,
            val: Some(v.into()),
            gte: true,
        }
    }

    pub fn percent(v: impl Into<String>) -> Self {
        Self {
            kind: CfvoType::Percent,
            val: Some(v.into()),
            gte: true,
        }
    }

    pub fn percentile(v: impl Into<String>) -> Self {
        Self {
            kind: CfvoType::Percentile,
            val: Some(v.into()),
            gte: true,
        }
    }

    pub fn formula(v: impl Into<String>) -> Self {
        Self {
            kind: CfvoType::Formula,
            val: Some(v.into()),
            gte: true,
        }
    }

    pub fn with_gte(mut self, gte: bool) -> Self {
        self.gte = gte;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorScaleSpec {
    pub cfvos: Vec<Cfvo>,
    pub colors: Vec<ColorSpec>,
}

impl ColorScaleSpec {
    pub fn two_color(
        min_cfvo: Cfvo,
        min_color: ColorSpec,
        max_cfvo: Cfvo,
        max_color: ColorSpec,
    ) -> Self {
        Self {
            cfvos: vec![min_cfvo, max_cfvo],
            colors: vec![min_color, max_color],
        }
    }

    pub fn three_color(
        min_cfvo: Cfvo,
        min_color: ColorSpec,
        mid_cfvo: Cfvo,
        mid_color: ColorSpec,
        max_cfvo: Cfvo,
        max_color: ColorSpec,
    ) -> Self {
        Self {
            cfvos: vec![min_cfvo, mid_cfvo, max_cfvo],
            colors: vec![min_color, mid_color, max_color],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Top10Spec {
    pub rank: u32,
    pub percent: bool,
    pub bottom: bool,
}

impl Default for Top10Spec {
    fn default() -> Self {
        Self {
            rank: 10,
            percent: false,
            bottom: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AboveAverageSpec {
    pub above: bool,
    pub equal_average: bool,
    pub std_dev: Option<u8>,
}

impl Default for AboveAverageSpec {
    fn default() -> Self {
        Self {
            above: true,
            equal_average: false,
            std_dev: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfRuleKind {
    CellIs {
        operator: CellIsOperator,
        formulas: Vec<String>,
    },
    Expression {
        formula: String,
    },
    ColorScale(ColorScaleSpec),
    DataBar(DataBarSpec),
    IconSet(IconSetSpec),
    Top10(Top10Spec),
    AboveAverage(AboveAverageSpec),
    DuplicateValues,
    UniqueValues,
    TextRule {
        operator: CfTextOperator,
        text: String,
        formula: Option<String>,
    },
    BlankErrorRule {
        blanks: bool,
        errors: bool,
        negated: bool,
        formula: Option<String>,
    },
    TimePeriod {
        period: CfTimePeriod,
        formula: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfRule {
    pub kind: CfRuleKind,
    pub dxf_id: Option<DxfId>,
    pub priority: u32,
    pub stop_if_true: bool,
    pub guid: Option<String>,
}

impl CfRule {
    pub fn new(priority: u32, kind: CfRuleKind, dxf_id: Option<DxfId>) -> Self {
        Self {
            kind,
            dxf_id,
            priority,
            stop_if_true: false,
            guid: None,
        }
    }

    pub fn with_stop_if_true(mut self, stop: bool) -> Self {
        self.stop_if_true = stop;
        self
    }

    pub fn with_guid(mut self, guid: impl Into<String>) -> Self {
        self.guid = Some(guid.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalFormattingBlock {
    pub sqref: Sqref,
    pub rules: Vec<CfRule>,
    pub is_x14_only: bool,
}

impl ConditionalFormattingBlock {
    pub fn new(sqref: Sqref, rules: Vec<CfRule>) -> Self {
        Self {
            sqref,
            rules,
            is_x14_only: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtendedCellStyle {
    pub base_style: Style,
    pub effective_style: Style,
    pub matched_rule_priorities: Vec<u32>,
    pub stopped_at_priority: Option<u32>,
    pub color_scale_argb: Option<u32>,
    pub data_bar: Option<ResolvedDataBar>,
    pub icon: Option<ResolvedCfIcon>,
    pub show_cell_value: bool,
}

impl ExtendedCellStyle {
    pub fn from_base(base: Style) -> Self {
        Self {
            effective_style: base.clone(),
            base_style: base,
            matched_rule_priorities: Vec::new(),
            stopped_at_priority: None,
            color_scale_argb: None,
            data_bar: None,
            icon: None,
            show_cell_value: true,
        }
    }
}
