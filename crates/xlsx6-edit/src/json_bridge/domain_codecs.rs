use std::collections::BTreeMap;

use xlsx6_formula::FillAxisDirection;
use xlsx6_grid::{
    BorderKind, CalcError, CalcMode, CellAddr, CellIsOperator, CellRect, CellValue, CfRuleKind,
    CfTextOperator, CfTimePeriod, CfvoType, ColorSpec, CustomFilterOp, DataBarAxisPosition,
    DataBarDirection, DateGroupingLevel, DateSystem, DxfId, DynamicFilterType, FillSpec,
    FilterColumnPredicate, GridLocaleId, HAlign, HyperlinkTarget, IconSetKind, PageOrientation,
    SheetId, SheetVisibility, SortByKind, Sqref, VAlign,
};

use crate::financial_model_builder::ConsolidateFunction;
use crate::find_replace::{MatchMode, SearchDirection, SearchScope, SearchTarget};
use crate::goal_seek_stats::{ConstraintRelation, VariableDomain};
use crate::pivot_engine::{DateBucketKind, PivotLayoutForm, PivotSummaryFn};
use crate::power_query_etl::{DataColumnType, EtlAggFn, FillNullDirection, JoinKind};
use crate::protection_audit::ColumnParseFormat;
use crate::schema_validator_inspector::RedactionStrategy;
use crate::sparklines_charts::{
    AxisScaleKind, ChartKind, LegendPlacement, SparklineEmptyMode, SparklineKind,
};
use crate::{
    BorderPreset, DataValidationKind, FillSeriesMode, GoToSpecialKind, PasteMathOp, PasteMode,
    TableTotalsFn, TextCaseTransform, ValidationErrorStyle,
};

use super::{req_field, req_str, JsonCodec, JsonValue};

impl JsonCodec for SheetId {
    fn to_json(&self) -> JsonValue {
        self.0.to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(SheetId(u16::from_json(v)?))
    }
}

impl JsonCodec for DxfId {
    fn to_json(&self) -> JsonValue {
        self.0.to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(DxfId(u32::from_json(v)?))
    }
}

impl JsonCodec for CellAddr {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.to_a1())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Str(s) => CellAddr::from_a1(s).map_err(|e| format!("{:?}", e)),
            JsonValue::Object(obj) => {
                let row: u32 = req_field(obj, "row")?;
                let col: u16 = req_field(obj, "col")?;
                CellAddr::new(row, col).map_err(|e| format!("{:?}", e))
            }
            _ => Err("expected A1 string or {row,col} for CellAddr".to_owned()),
        }
    }
}

impl JsonCodec for CellRect {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.to_a1_range())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        match v {
            JsonValue::Str(s) => CellRect::from_a1_range_lenient(s).map_err(|e| format!("{:?}", e)),
            JsonValue::Object(obj) => {
                let min_row: u32 = req_field(obj, "min_row")?;
                let min_col: u16 = req_field(obj, "min_col")?;
                let max_row: u32 = req_field(obj, "max_row")?;
                let max_col: u16 = req_field(obj, "max_col")?;
                CellRect::new(min_row, min_col, max_row, max_col).map_err(|e| format!("{:?}", e))
            }
            _ => Err("expected A1 range string or object for CellRect".to_owned()),
        }
    }
}

impl JsonCodec for Sqref {
    fn to_json(&self) -> JsonValue {
        self.0.to_json()
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        Ok(Sqref(Vec::<CellRect>::from_json(v)?))
    }
}

impl JsonCodec for CalcError {
    fn to_json(&self) -> JsonValue {
        JsonValue::Str(self.as_excel_str().to_owned())
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let s = v.as_str()?;
        CalcError::from_excel_str(s).ok_or_else(|| format!("unknown CalcError '{}'", s))
    }
}

impl JsonCodec for CellValue {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            CellValue::Blank => {
                m.insert("kind".to_owned(), JsonValue::Str("Blank".to_owned()));
            }
            CellValue::Number(n) => {
                m.insert("kind".to_owned(), JsonValue::Str("Number".to_owned()));
                m.insert("val".to_owned(), n.to_json());
            }
            CellValue::Text(s) => {
                m.insert("kind".to_owned(), JsonValue::Str("Text".to_owned()));
                m.insert("val".to_owned(), s.to_json());
            }
            CellValue::Bool(b) => {
                m.insert("kind".to_owned(), JsonValue::Str("Bool".to_owned()));
                m.insert("val".to_owned(), b.to_json());
            }
            CellValue::Error(e) => {
                m.insert("kind".to_owned(), JsonValue::Str("Error".to_owned()));
                m.insert("val".to_owned(), e.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "kind")? {
            "Blank" => Ok(CellValue::Blank),
            "Number" => Ok(CellValue::Number(req_field(obj, "val")?)),
            "Text" => Ok(CellValue::Text(req_field(obj, "val")?)),
            "Bool" => Ok(CellValue::Bool(req_field(obj, "val")?)),
            "Error" => Ok(CellValue::Error(req_field(obj, "val")?)),
            other => Err(format!("unknown CellValue kind '{}'", other)),
        }
    }
}

// Unit enums
impl_unit_enum_json!(PageOrientation, Portrait, Landscape);
impl_unit_enum_json!(DateSystem, Excel1900, Excel1904, Proleptic1900);
impl_unit_enum_json!(
    GridLocaleId,
    EnUs,
    EnGb,
    EnAu,
    EnCa,
    KoKr,
    JaJp,
    DeDe,
    DeAt,
    DeCh,
    FrFr,
    FrCa,
    FrCh,
    EsEs,
    EsMx,
    EsAr
);
impl_unit_enum_json!(BorderKind, None, Thin, Medium, Thick, Double, Dashed, Dotted);
impl_unit_enum_json!(HAlign, General, Left, Center, Right, Fill, Justify);
impl_unit_enum_json!(VAlign, Bottom, Center, Top);
impl_unit_enum_json!(SheetVisibility, Visible, Hidden, VeryHidden);
impl_unit_enum_json!(CalcMode, Auto, AutoNoTable, Manual);
impl_unit_enum_json!(FillAxisDirection, Down, Up, Right, Left);
impl_unit_enum_json!(DataBarDirection, Context, LeftToRight, RightToLeft);
impl_unit_enum_json!(DataBarAxisPosition, Automatic, Midpoint, None);
impl_unit_enum_json!(
    IconSetKind,
    Arrows3,
    Arrows3Gray,
    Flags3,
    TrafficLights3Unrimmed,
    TrafficLights3Rimmed,
    Signs3,
    Symbols3Circled,
    Symbols3Uncircled,
    Stars3,
    Triangles3,
    Arrows4,
    Arrows4Gray,
    RedToBlack4,
    Rating4,
    TrafficLights4,
    Arrows5,
    Arrows5Gray,
    Rating5,
    Quarters5,
    Boxes5,
    NoIcons
);
impl_unit_enum_json!(
    CellIsOperator,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
    Equal,
    NotEqual,
    Between,
    NotBetween
);
impl_unit_enum_json!(
    CfTimePeriod,
    Today,
    Yesterday,
    Tomorrow,
    Last7Days,
    ThisWeek,
    LastWeek,
    NextWeek,
    ThisMonth,
    LastMonth,
    NextMonth
);
impl_unit_enum_json!(
    CfTextOperator,
    ContainsText,
    NotContainsText,
    BeginsWith,
    EndsWith
);
impl_unit_enum_json!(CfvoType, Min, Max, AutoMin, AutoMax, Num, Percent, Percentile, Formula);
impl_unit_enum_json!(DateGroupingLevel, Year, Month, Day, Hour, Minute, Second);
impl_unit_enum_json!(
    CustomFilterOp,
    Equal,
    NotEqual,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual
);
impl_unit_enum_json!(
    DynamicFilterType,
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
    M12
);
impl_unit_enum_json!(SortByKind, Value, CellColor, FontColor, Icon);
impl_unit_enum_json!(
    BorderPreset,
    NoBorders,
    AllBorders,
    Outline,
    ThickBoxBorder,
    InsideGrid,
    InsideHorizontal,
    InsideVertical,
    TopEdge,
    BottomEdge,
    LeftEdge,
    RightEdge,
    TopAndBottom,
    TopAndThickBottom,
    TopAndDoubleBottom
);
impl_unit_enum_json!(
    PasteMode,
    All,
    ValuesOnly,
    FormulasOnly,
    FormatsOnly,
    ColumnWidthsOnly,
    AllExceptBorders,
    ValuesAndNumberFormats,
    FormulasAndNumberFormats
);
impl_unit_enum_json!(PasteMathOp, None, Add, Subtract, Multiply, Divide);
impl_unit_enum_json!(
    ConsolidateFunction,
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
    VarP
);
impl_unit_enum_json!(SearchTarget, Values, Formulas, FormattedDisplay, Notes);
impl_unit_enum_json!(SearchDirection, ByRows, ByColumns);
impl_unit_enum_json!(
    MatchMode,
    Substring,
    EntireCell,
    ExcelWildcard,
    PatternRegex
);
impl_unit_enum_json!(VariableDomain, Continuous, NonNegative, Integer, Binary);
impl_unit_enum_json!(ConstraintRelation, LessEqual, Equal, GreaterEqual);
impl_unit_enum_json!(
    PivotSummaryFn,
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
    VarP
);
impl_unit_enum_json!(DateBucketKind, Years, Quarters, Months, Days, Hours);
impl_unit_enum_json!(PivotLayoutForm, Compact, Outline, Tabular);
impl_unit_enum_json!(
    DataColumnType,
    Any,
    Number,
    Int64,
    Text,
    Logical,
    DateSerial
);
impl_unit_enum_json!(
    EtlAggFn,
    Sum,
    Average,
    Min,
    Max,
    CountRows,
    CountNonBlank,
    CountDistinct,
    Median,
    StdDevSample,
    TextConcatComma
);
impl_unit_enum_json!(JoinKind, Inner, LeftOuter, RightOuter, FullOuter, LeftAnti, RightAnti);
impl_unit_enum_json!(FillNullDirection, Down, Up);
impl_unit_enum_json!(TextCaseTransform, Upper, Lower, ProperTitle, Sentence);
impl_unit_enum_json!(
    ColumnParseFormat,
    General,
    Text,
    DateYmd,
    DateMdy,
    DateDmy,
    SkipColumn
);
impl_unit_enum_json!(
    RedactionStrategy,
    FixedMask,
    PartialMaskKeepEnds,
    DeterministicHashHex
);
impl_unit_enum_json!(
    FillSeriesMode,
    Auto,
    CopyCells,
    LinearTrend,
    GrowthTrend,
    DateDay,
    DateWeekday,
    DateMonth,
    DateYear
);
impl_unit_enum_json!(SparklineKind, Line, Column, WinLoss);
impl_unit_enum_json!(SparklineEmptyMode, Gaps, Zero, Span);
impl_unit_enum_json!(
    ChartKind,
    ColumnClustered,
    ColumnStacked,
    ColumnPercentStacked,
    BarClustered,
    BarStacked,
    BarPercentStacked,
    Line,
    LineMarkers,
    Area,
    AreaStacked,
    Scatter,
    Bubble,
    Pie,
    Doughnut,
    Radar,
    Waterfall,
    Histogram,
    BoxWhisker
);
impl_unit_enum_json!(AxisScaleKind, Linear, Log10);
impl_unit_enum_json!(LegendPlacement, None, Right, Bottom, Top, Left);
impl_unit_enum_json!(
    TableTotalsFn,
    None,
    Sum,
    Average,
    Count,
    CountNums,
    Max,
    Min,
    StdDev,
    Var
);
impl_unit_enum_json!(
    DataValidationKind,
    Any,
    Whole,
    Decimal,
    List,
    Date,
    Time,
    TextLength,
    Custom
);
impl_unit_enum_json!(ValidationErrorStyle, Stop, Warning, Information);

// Tagged payload enums
impl JsonCodec for ColorSpec {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            ColorSpec::Auto => {
                m.insert("type".to_owned(), JsonValue::Str("Auto".to_owned()));
            }
            ColorSpec::Argb(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Argb".to_owned()));
                m.insert("val".to_owned(), v.to_json());
            }
            ColorSpec::Theme { index, tint_bp } => {
                m.insert("type".to_owned(), JsonValue::Str("Theme".to_owned()));
                m.insert("index".to_owned(), index.to_json());
                m.insert("tint_bp".to_owned(), tint_bp.to_json());
            }
            ColorSpec::Indexed(i) => {
                m.insert("type".to_owned(), JsonValue::Str("Indexed".to_owned()));
                m.insert("val".to_owned(), i.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Auto" => Ok(ColorSpec::Auto),
            "Argb" => Ok(ColorSpec::Argb(req_field(obj, "val")?)),
            "Theme" => Ok(ColorSpec::Theme {
                index: req_field(obj, "index")?,
                tint_bp: req_field(obj, "tint_bp")?,
            }),
            "Indexed" => Ok(ColorSpec::Indexed(req_field(obj, "val")?)),
            o => Err(format!("unknown ColorSpec '{}'", o)),
        }
    }
}

impl JsonCodec for FillSpec {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            FillSpec::None => {
                m.insert("type".to_owned(), JsonValue::Str("None".to_owned()));
            }
            FillSpec::Gray125 => {
                m.insert("type".to_owned(), JsonValue::Str("Gray125".to_owned()));
            }
            FillSpec::Solid(c) => {
                m.insert("type".to_owned(), JsonValue::Str("Solid".to_owned()));
                m.insert("color".to_owned(), c.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "None" => Ok(FillSpec::None),
            "Gray125" => Ok(FillSpec::Gray125),
            "Solid" => Ok(FillSpec::Solid(req_field(obj, "color")?)),
            o => Err(format!("unknown FillSpec '{}'", o)),
        }
    }
}

impl JsonCodec for HyperlinkTarget {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            HyperlinkTarget::ExternalUrl(s) => {
                m.insert("type".to_owned(), JsonValue::Str("ExternalUrl".to_owned()));
                m.insert("val".to_owned(), s.to_json());
            }
            HyperlinkTarget::InternalLocation(s) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("InternalLocation".to_owned()),
                );
                m.insert("val".to_owned(), s.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "ExternalUrl" => Ok(HyperlinkTarget::ExternalUrl(req_field(obj, "val")?)),
            "InternalLocation" => Ok(HyperlinkTarget::InternalLocation(req_field(obj, "val")?)),
            o => Err(format!("unknown HyperlinkTarget '{}'", o)),
        }
    }
}

impl JsonCodec for CfRuleKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            CfRuleKind::CellIs { operator, formulas } => {
                m.insert("type".to_owned(), JsonValue::Str("CellIs".to_owned()));
                m.insert("operator".to_owned(), operator.to_json());
                m.insert("formulas".to_owned(), formulas.to_json());
            }
            CfRuleKind::Expression { formula } => {
                m.insert("type".to_owned(), JsonValue::Str("Expression".to_owned()));
                m.insert("formula".to_owned(), formula.to_json());
            }
            CfRuleKind::ColorScale(s) => {
                m.insert("type".to_owned(), JsonValue::Str("ColorScale".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::DataBar(s) => {
                m.insert("type".to_owned(), JsonValue::Str("DataBar".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::IconSet(s) => {
                m.insert("type".to_owned(), JsonValue::Str("IconSet".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::Top10(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Top10".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::AboveAverage(s) => {
                m.insert("type".to_owned(), JsonValue::Str("AboveAverage".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            CfRuleKind::DuplicateValues => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DuplicateValues".to_owned()),
                );
            }
            CfRuleKind::UniqueValues => {
                m.insert("type".to_owned(), JsonValue::Str("UniqueValues".to_owned()));
            }
            CfRuleKind::TextRule {
                operator,
                text,
                formula,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("TextRule".to_owned()));
                m.insert("operator".to_owned(), operator.to_json());
                m.insert("text".to_owned(), text.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CfRuleKind::BlankErrorRule {
                blanks,
                errors,
                negated,
                formula,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("BlankErrorRule".to_owned()),
                );
                m.insert("blanks".to_owned(), blanks.to_json());
                m.insert("errors".to_owned(), errors.to_json());
                m.insert("negated".to_owned(), negated.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CfRuleKind::TimePeriod { period, formula } => {
                m.insert("type".to_owned(), JsonValue::Str("TimePeriod".to_owned()));
                m.insert("period".to_owned(), period.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "CellIs" => Ok(CfRuleKind::CellIs {
                operator: req_field(obj, "operator")?,
                formulas: req_field(obj, "formulas")?,
            }),
            "Expression" => Ok(CfRuleKind::Expression {
                formula: req_field(obj, "formula")?,
            }),
            "ColorScale" => Ok(CfRuleKind::ColorScale(req_field(obj, "spec")?)),
            "DataBar" => Ok(CfRuleKind::DataBar(req_field(obj, "spec")?)),
            "IconSet" => Ok(CfRuleKind::IconSet(req_field(obj, "spec")?)),
            "Top10" => Ok(CfRuleKind::Top10(req_field(obj, "spec")?)),
            "AboveAverage" => Ok(CfRuleKind::AboveAverage(req_field(obj, "spec")?)),
            "DuplicateValues" => Ok(CfRuleKind::DuplicateValues),
            "UniqueValues" => Ok(CfRuleKind::UniqueValues),
            "TextRule" => Ok(CfRuleKind::TextRule {
                operator: req_field(obj, "operator")?,
                text: req_field(obj, "text")?,
                formula: req_field(obj, "formula")?,
            }),
            "BlankErrorRule" => Ok(CfRuleKind::BlankErrorRule {
                blanks: req_field(obj, "blanks")?,
                errors: req_field(obj, "errors")?,
                negated: req_field(obj, "negated")?,
                formula: req_field(obj, "formula")?,
            }),
            "TimePeriod" => Ok(CfRuleKind::TimePeriod {
                period: req_field(obj, "period")?,
                formula: req_field(obj, "formula")?,
            }),
            o => Err(format!("unknown CfRuleKind '{}'", o)),
        }
    }
}

impl JsonCodec for FilterColumnPredicate {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            FilterColumnPredicate::Values(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Values".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Custom(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Custom".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Dynamic(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Dynamic".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Top10(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Top10".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Color(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Color".to_owned()));
                m.insert("spec".to_owned(), s.to_json());
            }
            FilterColumnPredicate::Icon { icon_set, icon_id } => {
                m.insert("type".to_owned(), JsonValue::Str("Icon".to_owned()));
                m.insert("icon_set".to_owned(), icon_set.to_json());
                m.insert("icon_id".to_owned(), icon_id.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Values" => Ok(FilterColumnPredicate::Values(req_field(obj, "spec")?)),
            "Custom" => Ok(FilterColumnPredicate::Custom(req_field(obj, "spec")?)),
            "Dynamic" => Ok(FilterColumnPredicate::Dynamic(req_field(obj, "spec")?)),
            "Top10" => Ok(FilterColumnPredicate::Top10(req_field(obj, "spec")?)),
            "Color" => Ok(FilterColumnPredicate::Color(req_field(obj, "spec")?)),
            "Icon" => Ok(FilterColumnPredicate::Icon {
                icon_set: req_field(obj, "icon_set")?,
                icon_id: req_field(obj, "icon_id")?,
            }),
            o => Err(format!("unknown FilterColumnPredicate '{}'", o)),
        }
    }
}

impl JsonCodec for SearchScope {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            SearchScope::Selection(s, r) => {
                m.insert("type".to_owned(), JsonValue::Str("Selection".to_owned()));
                m.insert("sheet".to_owned(), s.to_json());
                m.insert("rect".to_owned(), r.to_json());
            }
            SearchScope::Sheet(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Sheet".to_owned()));
                m.insert("sheet".to_owned(), s.to_json());
            }
            SearchScope::Workbook => {
                m.insert("type".to_owned(), JsonValue::Str("Workbook".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Selection" => Ok(SearchScope::Selection(
                req_field(obj, "sheet")?,
                req_field(obj, "rect")?,
            )),
            "Sheet" => Ok(SearchScope::Sheet(req_field(obj, "sheet")?)),
            "Workbook" => Ok(SearchScope::Workbook),
            o => Err(format!("unknown SearchScope '{}'", o)),
        }
    }
}

impl JsonCodec for GoToSpecialKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            GoToSpecialKind::Blanks => {
                m.insert("type".to_owned(), JsonValue::Str("Blanks".to_owned()));
            }
            GoToSpecialKind::Constants(mask) => {
                m.insert("type".to_owned(), JsonValue::Str("Constants".to_owned()));
                m.insert("mask".to_owned(), mask.to_json());
            }
            GoToSpecialKind::Formulas(mask) => {
                m.insert("type".to_owned(), JsonValue::Str("Formulas".to_owned()));
                m.insert("mask".to_owned(), mask.to_json());
            }
            GoToSpecialKind::Notes => {
                m.insert("type".to_owned(), JsonValue::Str("Notes".to_owned()));
            }
            GoToSpecialKind::ConditionalFormats => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ConditionalFormats".to_owned()),
                );
            }
            GoToSpecialKind::DataValidations => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DataValidations".to_owned()),
                );
            }
            GoToSpecialKind::VisibleCellsOnly => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("VisibleCellsOnly".to_owned()),
                );
            }
            GoToSpecialKind::RowDifferences { comparison_col } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RowDifferences".to_owned()),
                );
                m.insert("comparison_col".to_owned(), comparison_col.to_json());
            }
            GoToSpecialKind::ColumnDifferences { comparison_row } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ColumnDifferences".to_owned()),
                );
                m.insert("comparison_row".to_owned(), comparison_row.to_json());
            }
            GoToSpecialKind::LastCell => {
                m.insert("type".to_owned(), JsonValue::Str("LastCell".to_owned()));
            }
            GoToSpecialKind::MergedCells => {
                m.insert("type".to_owned(), JsonValue::Str("MergedCells".to_owned()));
            }
            GoToSpecialKind::SpillRanges => {
                m.insert("type".to_owned(), JsonValue::Str("SpillRanges".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Blanks" => Ok(GoToSpecialKind::Blanks),
            "Constants" => Ok(GoToSpecialKind::Constants(req_field(obj, "mask")?)),
            "Formulas" => Ok(GoToSpecialKind::Formulas(req_field(obj, "mask")?)),
            "Notes" => Ok(GoToSpecialKind::Notes),
            "ConditionalFormats" => Ok(GoToSpecialKind::ConditionalFormats),
            "DataValidations" => Ok(GoToSpecialKind::DataValidations),
            "VisibleCellsOnly" => Ok(GoToSpecialKind::VisibleCellsOnly),
            "RowDifferences" => Ok(GoToSpecialKind::RowDifferences {
                comparison_col: req_field(obj, "comparison_col")?,
            }),
            "ColumnDifferences" => Ok(GoToSpecialKind::ColumnDifferences {
                comparison_row: req_field(obj, "comparison_row")?,
            }),
            "LastCell" => Ok(GoToSpecialKind::LastCell),
            "MergedCells" => Ok(GoToSpecialKind::MergedCells),
            "SpillRanges" => Ok(GoToSpecialKind::SpillRanges),
            o => Err(format!("unknown GoToSpecialKind '{}'", o)),
        }
    }
}
