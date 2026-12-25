use std::collections::BTreeMap;

use crate::goal_seek_stats::SolverObjectiveKind;
use crate::pivot_engine::{
    FieldBucketing, PivotBaseItem, PivotFieldSortMode, PivotSource, ShowValuesAs,
};
use crate::power_query_etl::{ComputedColExpr, RowFilterPredicate, WindowFunctionKind};
use crate::{CollabOp, EtlStep};

use super::{req_field, req_str, JsonCodec, JsonValue};

impl JsonCodec for SolverObjectiveKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            SolverObjectiveKind::Maximize => {
                m.insert("type".to_owned(), JsonValue::Str("Maximize".to_owned()));
            }
            SolverObjectiveKind::Minimize => {
                m.insert("type".to_owned(), JsonValue::Str("Minimize".to_owned()));
            }
            SolverObjectiveKind::ValueOf(x) => {
                m.insert("type".to_owned(), JsonValue::Str("ValueOf".to_owned()));
                m.insert("val".to_owned(), x.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Maximize" => Ok(SolverObjectiveKind::Maximize),
            "Minimize" => Ok(SolverObjectiveKind::Minimize),
            "ValueOf" => Ok(SolverObjectiveKind::ValueOf(req_field(obj, "val")?)),
            o => Err(format!("unknown SolverObjectiveKind '{}'", o)),
        }
    }
}

impl JsonCodec for PivotSource {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            PivotSource::Range { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("Range".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            PivotSource::Table { name } => {
                m.insert("type".to_owned(), JsonValue::Str("Table".to_owned()));
                m.insert("name".to_owned(), name.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Range" => Ok(PivotSource::Range {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "Table" => Ok(PivotSource::Table {
                name: req_field(obj, "name")?,
            }),
            o => Err(format!("unknown PivotSource '{}'", o)),
        }
    }
}

impl JsonCodec for PivotBaseItem {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            PivotBaseItem::Specific(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Specific".to_owned()));
                m.insert("val".to_owned(), s.to_json());
            }
            PivotBaseItem::Previous => {
                m.insert("type".to_owned(), JsonValue::Str("Previous".to_owned()));
            }
            PivotBaseItem::Next => {
                m.insert("type".to_owned(), JsonValue::Str("Next".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Specific" => Ok(PivotBaseItem::Specific(req_field(obj, "val")?)),
            "Previous" => Ok(PivotBaseItem::Previous),
            "Next" => Ok(PivotBaseItem::Next),
            o => Err(format!("unknown PivotBaseItem '{}'", o)),
        }
    }
}

impl JsonCodec for ShowValuesAs {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            ShowValuesAs::Normal => {
                m.insert("type".to_owned(), JsonValue::Str("Normal".to_owned()));
            }
            ShowValuesAs::PercentOfGrandTotal => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfGrandTotal".to_owned()),
                );
            }
            ShowValuesAs::PercentOfColumnTotal => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfColumnTotal".to_owned()),
                );
            }
            ShowValuesAs::PercentOfRowTotal => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfRowTotal".to_owned()),
                );
            }
            ShowValuesAs::PercentOfParentRow => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentOfParentRow".to_owned()),
                );
            }
            ShowValuesAs::DifferenceFrom {
                base_field,
                base_item,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DifferenceFrom".to_owned()),
                );
                m.insert("base_field".to_owned(), base_field.to_json());
                m.insert("base_item".to_owned(), base_item.to_json());
            }
            ShowValuesAs::PercentDifferenceFrom {
                base_field,
                base_item,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PercentDifferenceFrom".to_owned()),
                );
                m.insert("base_field".to_owned(), base_field.to_json());
                m.insert("base_item".to_owned(), base_item.to_json());
            }
            ShowValuesAs::RunningTotalIn { base_field } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RunningTotalIn".to_owned()),
                );
                m.insert("base_field".to_owned(), base_field.to_json());
            }
            ShowValuesAs::Index => {
                m.insert("type".to_owned(), JsonValue::Str("Index".to_owned()));
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Normal" => Ok(ShowValuesAs::Normal),
            "PercentOfGrandTotal" => Ok(ShowValuesAs::PercentOfGrandTotal),
            "PercentOfColumnTotal" => Ok(ShowValuesAs::PercentOfColumnTotal),
            "PercentOfRowTotal" => Ok(ShowValuesAs::PercentOfRowTotal),
            "PercentOfParentRow" => Ok(ShowValuesAs::PercentOfParentRow),
            "DifferenceFrom" => Ok(ShowValuesAs::DifferenceFrom {
                base_field: req_field(obj, "base_field")?,
                base_item: req_field(obj, "base_item")?,
            }),
            "PercentDifferenceFrom" => Ok(ShowValuesAs::PercentDifferenceFrom {
                base_field: req_field(obj, "base_field")?,
                base_item: req_field(obj, "base_item")?,
            }),
            "RunningTotalIn" => Ok(ShowValuesAs::RunningTotalIn {
                base_field: req_field(obj, "base_field")?,
            }),
            "Index" => Ok(ShowValuesAs::Index),
            o => Err(format!("unknown ShowValuesAs '{}'", o)),
        }
    }
}

impl JsonCodec for FieldBucketing {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            FieldBucketing::None => {
                m.insert("type".to_owned(), JsonValue::Str("None".to_owned()));
            }
            FieldBucketing::Date(k) => {
                m.insert("type".to_owned(), JsonValue::Str("Date".to_owned()));
                m.insert("kind".to_owned(), k.to_json());
            }
            FieldBucketing::NumericBins(b) => {
                m.insert("type".to_owned(), JsonValue::Str("NumericBins".to_owned()));
                m.insert("bins".to_owned(), b.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "None" => Ok(FieldBucketing::None),
            "Date" => Ok(FieldBucketing::Date(req_field(obj, "kind")?)),
            "NumericBins" => Ok(FieldBucketing::NumericBins(req_field(obj, "bins")?)),
            o => Err(format!("unknown FieldBucketing '{}'", o)),
        }
    }
}

impl JsonCodec for PivotFieldSortMode {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            PivotFieldSortMode::Ascending => {
                m.insert("type".to_owned(), JsonValue::Str("Ascending".to_owned()));
            }
            PivotFieldSortMode::Descending => {
                m.insert("type".to_owned(), JsonValue::Str("Descending".to_owned()));
            }
            PivotFieldSortMode::ByValueAsc(i) => {
                m.insert("type".to_owned(), JsonValue::Str("ByValueAsc".to_owned()));
                m.insert("idx".to_owned(), i.to_json());
            }
            PivotFieldSortMode::ByValueDesc(i) => {
                m.insert("type".to_owned(), JsonValue::Str("ByValueDesc".to_owned()));
                m.insert("idx".to_owned(), i.to_json());
            }
            PivotFieldSortMode::CustomList(l) => {
                m.insert("type".to_owned(), JsonValue::Str("CustomList".to_owned()));
                m.insert("list".to_owned(), l.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Ascending" => Ok(PivotFieldSortMode::Ascending),
            "Descending" => Ok(PivotFieldSortMode::Descending),
            "ByValueAsc" => Ok(PivotFieldSortMode::ByValueAsc(req_field(obj, "idx")?)),
            "ByValueDesc" => Ok(PivotFieldSortMode::ByValueDesc(req_field(obj, "idx")?)),
            "CustomList" => Ok(PivotFieldSortMode::CustomList(req_field(obj, "list")?)),
            o => Err(format!("unknown PivotFieldSortMode '{}'", o)),
        }
    }
}

impl JsonCodec for RowFilterPredicate {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            RowFilterPredicate::NotNull { col } => {
                m.insert("type".to_owned(), JsonValue::Str("NotNull".to_owned()));
                m.insert("col".to_owned(), col.to_json());
            }
            RowFilterPredicate::IsNull { col } => {
                m.insert("type".to_owned(), JsonValue::Str("IsNull".to_owned()));
                m.insert("col".to_owned(), col.to_json());
            }
            RowFilterPredicate::Equals { col, target } => {
                m.insert("type".to_owned(), JsonValue::Str("Equals".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("target".to_owned(), target.to_json());
            }
            RowFilterPredicate::NotEquals { col, target } => {
                m.insert("type".to_owned(), JsonValue::Str("NotEquals".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("target".to_owned(), target.to_json());
            }
            RowFilterPredicate::GreaterThan { col, bound } => {
                m.insert("type".to_owned(), JsonValue::Str("GreaterThan".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::GreaterOrEqual { col, bound } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("GreaterOrEqual".to_owned()),
                );
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::LessThan { col, bound } => {
                m.insert("type".to_owned(), JsonValue::Str("LessThan".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::LessOrEqual { col, bound } => {
                m.insert("type".to_owned(), JsonValue::Str("LessOrEqual".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("bound".to_owned(), bound.to_json());
            }
            RowFilterPredicate::Between { col, lo, hi } => {
                m.insert("type".to_owned(), JsonValue::Str("Between".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("lo".to_owned(), lo.to_json());
                m.insert("hi".to_owned(), hi.to_json());
            }
            RowFilterPredicate::TextContains {
                col,
                needle,
                case_sensitive,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("TextContains".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("needle".to_owned(), needle.to_json());
                m.insert("case_sensitive".to_owned(), case_sensitive.to_json());
            }
            RowFilterPredicate::TextStartsWith {
                col,
                prefix,
                case_sensitive,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("TextStartsWith".to_owned()),
                );
                m.insert("col".to_owned(), col.to_json());
                m.insert("prefix".to_owned(), prefix.to_json());
                m.insert("case_sensitive".to_owned(), case_sensitive.to_json());
            }
            RowFilterPredicate::TextEndsWith {
                col,
                suffix,
                case_sensitive,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("TextEndsWith".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("suffix".to_owned(), suffix.to_json());
                m.insert("case_sensitive".to_owned(), case_sensitive.to_json());
            }
            RowFilterPredicate::InSet { col, items } => {
                m.insert("type".to_owned(), JsonValue::Str("InSet".to_owned()));
                m.insert("col".to_owned(), col.to_json());
                m.insert("items".to_owned(), items.to_json());
            }
            RowFilterPredicate::And(v) => {
                m.insert("type".to_owned(), JsonValue::Str("And".to_owned()));
                m.insert("items".to_owned(), v.to_json());
            }
            RowFilterPredicate::Or(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Or".to_owned()));
                m.insert("items".to_owned(), v.to_json());
            }
            RowFilterPredicate::Not(inner) => {
                m.insert("type".to_owned(), JsonValue::Str("Not".to_owned()));
                m.insert("inner".to_owned(), inner.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "NotNull" => Ok(RowFilterPredicate::NotNull {
                col: req_field(obj, "col")?,
            }),
            "IsNull" => Ok(RowFilterPredicate::IsNull {
                col: req_field(obj, "col")?,
            }),
            "Equals" => Ok(RowFilterPredicate::Equals {
                col: req_field(obj, "col")?,
                target: req_field(obj, "target")?,
            }),
            "NotEquals" => Ok(RowFilterPredicate::NotEquals {
                col: req_field(obj, "col")?,
                target: req_field(obj, "target")?,
            }),
            "GreaterThan" => Ok(RowFilterPredicate::GreaterThan {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "GreaterOrEqual" => Ok(RowFilterPredicate::GreaterOrEqual {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "LessThan" => Ok(RowFilterPredicate::LessThan {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "LessOrEqual" => Ok(RowFilterPredicate::LessOrEqual {
                col: req_field(obj, "col")?,
                bound: req_field(obj, "bound")?,
            }),
            "Between" => Ok(RowFilterPredicate::Between {
                col: req_field(obj, "col")?,
                lo: req_field(obj, "lo")?,
                hi: req_field(obj, "hi")?,
            }),
            "TextContains" => Ok(RowFilterPredicate::TextContains {
                col: req_field(obj, "col")?,
                needle: req_field(obj, "needle")?,
                case_sensitive: req_field(obj, "case_sensitive")?,
            }),
            "TextStartsWith" => Ok(RowFilterPredicate::TextStartsWith {
                col: req_field(obj, "col")?,
                prefix: req_field(obj, "prefix")?,
                case_sensitive: req_field(obj, "case_sensitive")?,
            }),
            "TextEndsWith" => Ok(RowFilterPredicate::TextEndsWith {
                col: req_field(obj, "col")?,
                suffix: req_field(obj, "suffix")?,
                case_sensitive: req_field(obj, "case_sensitive")?,
            }),
            "InSet" => Ok(RowFilterPredicate::InSet {
                col: req_field(obj, "col")?,
                items: req_field(obj, "items")?,
            }),
            "And" => Ok(RowFilterPredicate::And(req_field(obj, "items")?)),
            "Or" => Ok(RowFilterPredicate::Or(req_field(obj, "items")?)),
            "Not" => Ok(RowFilterPredicate::Not(req_field(obj, "inner")?)),
            o => Err(format!("unknown RowFilterPredicate '{}'", o)),
        }
    }
}

impl JsonCodec for ComputedColExpr {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            ComputedColExpr::Const(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Const".to_owned()));
                m.insert("val".to_owned(), v.to_json());
            }
            ComputedColExpr::Column(s) => {
                m.insert("type".to_owned(), JsonValue::Str("Column".to_owned()));
                m.insert("col".to_owned(), s.to_json());
            }
            ComputedColExpr::Add(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Add".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Sub(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Sub".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Mul(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Mul".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Div(a, b) => {
                m.insert("type".to_owned(), JsonValue::Str("Div".to_owned()));
                m.insert("a".to_owned(), a.to_json());
                m.insert("b".to_owned(), b.to_json());
            }
            ComputedColExpr::Concat { parts, separator } => {
                m.insert("type".to_owned(), JsonValue::Str("Concat".to_owned()));
                m.insert("parts".to_owned(), parts.to_json());
                m.insert("separator".to_owned(), separator.to_json());
            }
            ComputedColExpr::Coalesce(v) => {
                m.insert("type".to_owned(), JsonValue::Str("Coalesce".to_owned()));
                m.insert("parts".to_owned(), v.to_json());
            }
            ComputedColExpr::Round(e, d) => {
                m.insert("type".to_owned(), JsonValue::Str("Round".to_owned()));
                m.insert("expr".to_owned(), e.to_json());
                m.insert("digits".to_owned(), d.to_json());
            }
            ComputedColExpr::IfGtZero {
                cond,
                when_pos,
                otherwise,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("IfGtZero".to_owned()));
                m.insert("cond".to_owned(), cond.to_json());
                m.insert("when_pos".to_owned(), when_pos.to_json());
                m.insert("otherwise".to_owned(), otherwise.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Const" => Ok(ComputedColExpr::Const(req_field(obj, "val")?)),
            "Column" => Ok(ComputedColExpr::Column(req_field(obj, "col")?)),
            "Add" => Ok(ComputedColExpr::Add(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Sub" => Ok(ComputedColExpr::Sub(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Mul" => Ok(ComputedColExpr::Mul(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Div" => Ok(ComputedColExpr::Div(
                req_field(obj, "a")?,
                req_field(obj, "b")?,
            )),
            "Concat" => Ok(ComputedColExpr::Concat {
                parts: req_field(obj, "parts")?,
                separator: req_field(obj, "separator")?,
            }),
            "Coalesce" => Ok(ComputedColExpr::Coalesce(req_field(obj, "parts")?)),
            "Round" => Ok(ComputedColExpr::Round(
                req_field(obj, "expr")?,
                req_field(obj, "digits")?,
            )),
            "IfGtZero" => Ok(ComputedColExpr::IfGtZero {
                cond: req_field(obj, "cond")?,
                when_pos: req_field(obj, "when_pos")?,
                otherwise: req_field(obj, "otherwise")?,
            }),
            o => Err(format!("unknown ComputedColExpr '{}'", o)),
        }
    }
}

impl JsonCodec for WindowFunctionKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            WindowFunctionKind::RowNumber => {
                m.insert("type".to_owned(), JsonValue::Str("RowNumber".to_owned()));
            }
            WindowFunctionKind::Rank => {
                m.insert("type".to_owned(), JsonValue::Str("Rank".to_owned()));
            }
            WindowFunctionKind::DenseRank => {
                m.insert("type".to_owned(), JsonValue::Str("DenseRank".to_owned()));
            }
            WindowFunctionKind::CumulativeSum { value_col } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("CumulativeSum".to_owned()),
                );
                m.insert("value_col".to_owned(), value_col.to_json());
            }
            WindowFunctionKind::MovingAverage { value_col, window } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MovingAverage".to_owned()),
                );
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("window".to_owned(), window.to_json());
            }
            WindowFunctionKind::Lag { value_col, offset } => {
                m.insert("type".to_owned(), JsonValue::Str("Lag".to_owned()));
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("offset".to_owned(), offset.to_json());
            }
            WindowFunctionKind::Lead { value_col, offset } => {
                m.insert("type".to_owned(), JsonValue::Str("Lead".to_owned()));
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("offset".to_owned(), offset.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "RowNumber" => Ok(WindowFunctionKind::RowNumber),
            "Rank" => Ok(WindowFunctionKind::Rank),
            "DenseRank" => Ok(WindowFunctionKind::DenseRank),
            "CumulativeSum" => Ok(WindowFunctionKind::CumulativeSum {
                value_col: req_field(obj, "value_col")?,
            }),
            "MovingAverage" => Ok(WindowFunctionKind::MovingAverage {
                value_col: req_field(obj, "value_col")?,
                window: req_field(obj, "window")?,
            }),
            "Lag" => Ok(WindowFunctionKind::Lag {
                value_col: req_field(obj, "value_col")?,
                offset: req_field(obj, "offset")?,
            }),
            "Lead" => Ok(WindowFunctionKind::Lead {
                value_col: req_field(obj, "value_col")?,
                offset: req_field(obj, "offset")?,
            }),
            o => Err(format!("unknown WindowFunctionKind '{}'", o)),
        }
    }
}

impl JsonCodec for EtlStep {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            EtlStep::SelectColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SelectColumns".to_owned()),
                );
                m.insert("cols".to_owned(), v.to_json());
            }
            EtlStep::RemoveColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RemoveColumns".to_owned()),
                );
                m.insert("cols".to_owned(), v.to_json());
            }
            EtlStep::RenameColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("RenameColumns".to_owned()),
                );
                m.insert("pairs".to_owned(), v.to_json());
            }
            EtlStep::ChangeColumnTypes(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ChangeColumnTypes".to_owned()),
                );
                m.insert("pairs".to_owned(), v.to_json());
            }
            EtlStep::FilterRows(p) => {
                m.insert("type".to_owned(), JsonValue::Str("FilterRows".to_owned()));
                m.insert("pred".to_owned(), p.to_json());
            }
            EtlStep::SortRows(v) => {
                m.insert("type".to_owned(), JsonValue::Str("SortRows".to_owned()));
                m.insert("keys".to_owned(), v.to_json());
            }
            EtlStep::KeepTopRows(n) => {
                m.insert("type".to_owned(), JsonValue::Str("KeepTopRows".to_owned()));
                m.insert("n".to_owned(), n.to_json());
            }
            EtlStep::SkipTopRows(n) => {
                m.insert("type".to_owned(), JsonValue::Str("SkipTopRows".to_owned()));
                m.insert("n".to_owned(), n.to_json());
            }
            EtlStep::DistinctByColumns(v) => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DistinctByColumns".to_owned()),
                );
                m.insert("cols".to_owned(), v.to_json());
            }
            EtlStep::FillBlankCells { columns, direction } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("FillBlankCells".to_owned()),
                );
                m.insert("columns".to_owned(), columns.to_json());
                m.insert("direction".to_owned(), direction.to_json());
            }
            EtlStep::ReplaceTextInColumns {
                columns,
                old_text,
                new_text,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("ReplaceTextInColumns".to_owned()),
                );
                m.insert("columns".to_owned(), columns.to_json());
                m.insert("old_text".to_owned(), old_text.to_json());
                m.insert("new_text".to_owned(), new_text.to_json());
            }
            EtlStep::SplitColumnByDelimiter {
                column,
                delimiter,
                new_names,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SplitColumnByDelimiter".to_owned()),
                );
                m.insert("column".to_owned(), column.to_json());
                m.insert("delimiter".to_owned(), delimiter.to_json());
                m.insert("new_names".to_owned(), new_names.to_json());
            }
            EtlStep::MergeColumns {
                columns,
                separator,
                output_name,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("MergeColumns".to_owned()));
                m.insert("columns".to_owned(), columns.to_json());
                m.insert("separator".to_owned(), separator.to_json());
                m.insert("output_name".to_owned(), output_name.to_json());
            }
            EtlStep::UnpivotColumns {
                id_columns,
                attribute_col_name,
                value_col_name,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UnpivotColumns".to_owned()),
                );
                m.insert("id_columns".to_owned(), id_columns.to_json());
                m.insert(
                    "attribute_col_name".to_owned(),
                    attribute_col_name.to_json(),
                );
                m.insert("value_col_name".to_owned(), value_col_name.to_json());
            }
            EtlStep::PivotColumn {
                pivot_col,
                value_col,
                agg,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("PivotColumn".to_owned()));
                m.insert("pivot_col".to_owned(), pivot_col.to_json());
                m.insert("value_col".to_owned(), value_col.to_json());
                m.insert("agg".to_owned(), agg.to_json());
            }
            EtlStep::GroupByAggregate {
                key_columns,
                aggregations,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("GroupByAggregate".to_owned()),
                );
                m.insert("key_columns".to_owned(), key_columns.to_json());
                m.insert("aggregations".to_owned(), aggregations.to_json());
            }
            EtlStep::JoinWithFrame {
                right,
                left_keys,
                right_keys,
                kind,
                right_prefix,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("JoinWithFrame".to_owned()),
                );
                m.insert("right".to_owned(), right.to_json());
                m.insert("left_keys".to_owned(), left_keys.to_json());
                m.insert("right_keys".to_owned(), right_keys.to_json());
                m.insert("kind".to_owned(), kind.to_json());
                m.insert("right_prefix".to_owned(), right_prefix.to_json());
            }
            EtlStep::AppendUnion(df) => {
                m.insert("type".to_owned(), JsonValue::Str("AppendUnion".to_owned()));
                m.insert("df".to_owned(), df.to_json());
            }
            EtlStep::AddIndexColumn {
                name,
                start_at,
                step,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddIndexColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("start_at".to_owned(), start_at.to_json());
                m.insert("step".to_owned(), step.to_json());
            }
            EtlStep::AddComputedColumn { name, expr } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddComputedColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("expr".to_owned(), expr.to_json());
            }
            EtlStep::AddWindowColumn {
                name,
                partition_by,
                order_by,
                kind,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("AddWindowColumn".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("partition_by".to_owned(), partition_by.to_json());
                m.insert("order_by".to_owned(), order_by.to_json());
                m.insert("kind".to_owned(), kind.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "SelectColumns" => Ok(EtlStep::SelectColumns(req_field(obj, "cols")?)),
            "RemoveColumns" => Ok(EtlStep::RemoveColumns(req_field(obj, "cols")?)),
            "RenameColumns" => Ok(EtlStep::RenameColumns(req_field(obj, "pairs")?)),
            "ChangeColumnTypes" => Ok(EtlStep::ChangeColumnTypes(req_field(obj, "pairs")?)),
            "FilterRows" => Ok(EtlStep::FilterRows(req_field(obj, "pred")?)),
            "SortRows" => Ok(EtlStep::SortRows(req_field(obj, "keys")?)),
            "KeepTopRows" => Ok(EtlStep::KeepTopRows(req_field(obj, "n")?)),
            "SkipTopRows" => Ok(EtlStep::SkipTopRows(req_field(obj, "n")?)),
            "DistinctByColumns" => Ok(EtlStep::DistinctByColumns(req_field(obj, "cols")?)),
            "FillBlankCells" => Ok(EtlStep::FillBlankCells {
                columns: req_field(obj, "columns")?,
                direction: req_field(obj, "direction")?,
            }),
            "ReplaceTextInColumns" => Ok(EtlStep::ReplaceTextInColumns {
                columns: req_field(obj, "columns")?,
                old_text: req_field(obj, "old_text")?,
                new_text: req_field(obj, "new_text")?,
            }),
            "SplitColumnByDelimiter" => Ok(EtlStep::SplitColumnByDelimiter {
                column: req_field(obj, "column")?,
                delimiter: req_field(obj, "delimiter")?,
                new_names: req_field(obj, "new_names")?,
            }),
            "MergeColumns" => Ok(EtlStep::MergeColumns {
                columns: req_field(obj, "columns")?,
                separator: req_field(obj, "separator")?,
                output_name: req_field(obj, "output_name")?,
            }),
            "UnpivotColumns" => Ok(EtlStep::UnpivotColumns {
                id_columns: req_field(obj, "id_columns")?,
                attribute_col_name: req_field(obj, "attribute_col_name")?,
                value_col_name: req_field(obj, "value_col_name")?,
            }),
            "PivotColumn" => Ok(EtlStep::PivotColumn {
                pivot_col: req_field(obj, "pivot_col")?,
                value_col: req_field(obj, "value_col")?,
                agg: req_field(obj, "agg")?,
            }),
            "GroupByAggregate" => Ok(EtlStep::GroupByAggregate {
                key_columns: req_field(obj, "key_columns")?,
                aggregations: req_field(obj, "aggregations")?,
            }),
            "JoinWithFrame" => Ok(EtlStep::JoinWithFrame {
                right: req_field(obj, "right")?,
                left_keys: req_field(obj, "left_keys")?,
                right_keys: req_field(obj, "right_keys")?,
                kind: req_field(obj, "kind")?,
                right_prefix: req_field(obj, "right_prefix")?,
            }),
            "AppendUnion" => Ok(EtlStep::AppendUnion(req_field(obj, "df")?)),
            "AddIndexColumn" => Ok(EtlStep::AddIndexColumn {
                name: req_field(obj, "name")?,
                start_at: req_field(obj, "start_at")?,
                step: req_field(obj, "step")?,
            }),
            "AddComputedColumn" => Ok(EtlStep::AddComputedColumn {
                name: req_field(obj, "name")?,
                expr: req_field(obj, "expr")?,
            }),
            "AddWindowColumn" => Ok(EtlStep::AddWindowColumn {
                name: req_field(obj, "name")?,
                partition_by: req_field(obj, "partition_by")?,
                order_by: req_field(obj, "order_by")?,
                kind: req_field(obj, "kind")?,
            }),
            o => Err(format!("unknown EtlStep '{}'", o)),
        }
    }
}

impl JsonCodec for CollabOp {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            CollabOp::NoOp => {
                m.insert("type".to_owned(), JsonValue::Str("NoOp".to_owned()));
            }
            CollabOp::SetCellValue { sheet, addr, value } => {
                m.insert("type".to_owned(), JsonValue::Str("SetCellValue".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("value".to_owned(), value.to_json());
            }
            CollabOp::SetCellFormula {
                sheet,
                addr,
                formula,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellFormula".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CollabOp::ClearRange { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("ClearRange".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            CollabOp::PatchRangeStyle { sheet, rect, patch } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("PatchRangeStyle".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
                m.insert("patch".to_owned(), patch.to_json());
            }
            CollabOp::InsertRows {
                sheet,
                at_row,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("InsertRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_row".to_owned(), at_row.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::DeleteRows {
                sheet,
                at_row,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("DeleteRows".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_row".to_owned(), at_row.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::InsertCols {
                sheet,
                at_col,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("InsertCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_col".to_owned(), at_col.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::DeleteCols {
                sheet,
                at_col,
                count,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("DeleteCols".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("at_col".to_owned(), at_col.to_json());
                m.insert("count".to_owned(), count.to_json());
            }
            CollabOp::SetRowHeight {
                sheet,
                row,
                height_pt,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("SetRowHeight".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("row".to_owned(), row.to_json());
                m.insert("height_pt".to_owned(), height_pt.to_json());
            }
            CollabOp::SetColWidth {
                sheet,
                col,
                width_chars,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("SetColWidth".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("col".to_owned(), col.to_json());
                m.insert("width_chars".to_owned(), width_chars.to_json());
            }
            CollabOp::SetRowsHidden {
                sheet,
                min_row,
                max_row,
                hidden,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetRowsHidden".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_row".to_owned(), min_row.to_json());
                m.insert("max_row".to_owned(), max_row.to_json());
                m.insert("hidden".to_owned(), hidden.to_json());
            }
            CollabOp::SetColsHidden {
                sheet,
                min_col,
                max_col,
                hidden,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetColsHidden".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("min_col".to_owned(), min_col.to_json());
                m.insert("max_col".to_owned(), max_col.to_json());
                m.insert("hidden".to_owned(), hidden.to_json());
            }
            CollabOp::AddMerge { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("AddMerge".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            CollabOp::RemoveMerge { sheet, rect } => {
                m.insert("type".to_owned(), JsonValue::Str("RemoveMerge".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("rect".to_owned(), rect.to_json());
            }
            CollabOp::InsertSheet { at_index, name } => {
                m.insert("type".to_owned(), JsonValue::Str("InsertSheet".to_owned()));
                m.insert("at_index".to_owned(), at_index.to_json());
                m.insert("name".to_owned(), name.to_json());
            }
            CollabOp::RenameSheet { sheet, new_name } => {
                m.insert("type".to_owned(), JsonValue::Str("RenameSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("new_name".to_owned(), new_name.to_json());
            }
            CollabOp::DeleteSheet { sheet } => {
                m.insert("type".to_owned(), JsonValue::Str("DeleteSheet".to_owned()));
                m.insert("sheet".to_owned(), sheet.to_json());
            }
            CollabOp::UpsertDefinedName {
                name,
                local_sheet,
                formula,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("UpsertDefinedName".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("local_sheet".to_owned(), local_sheet.to_json());
                m.insert("formula".to_owned(), formula.to_json());
            }
            CollabOp::DeleteDefinedName { name, local_sheet } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("DeleteDefinedName".to_owned()),
                );
                m.insert("name".to_owned(), name.to_json());
                m.insert("local_sheet".to_owned(), local_sheet.to_json());
            }
            CollabOp::SetCellNoteText {
                sheet,
                addr,
                author,
                text,
            } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("SetCellNoteText".to_owned()),
                );
                m.insert("sheet".to_owned(), sheet.to_json());
                m.insert("addr".to_owned(), addr.to_json());
                m.insert("author".to_owned(), author.to_json());
                m.insert("text".to_owned(), text.to_json());
            }
            CollabOp::Batch(ops) => {
                m.insert("type".to_owned(), JsonValue::Str("Batch".to_owned()));
                m.insert("ops".to_owned(), ops.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "NoOp" => Ok(CollabOp::NoOp),
            "SetCellValue" => Ok(CollabOp::SetCellValue {
                sheet: req_field(obj, "sheet")?,
                addr: req_field(obj, "addr")?,
                value: req_field(obj, "value")?,
            }),
            "SetCellFormula" => Ok(CollabOp::SetCellFormula {
                sheet: req_field(obj, "sheet")?,
                addr: req_field(obj, "addr")?,
                formula: req_field(obj, "formula")?,
            }),
            "ClearRange" => Ok(CollabOp::ClearRange {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "PatchRangeStyle" => Ok(CollabOp::PatchRangeStyle {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
                patch: req_field(obj, "patch")?,
            }),
            "InsertRows" => Ok(CollabOp::InsertRows {
                sheet: req_field(obj, "sheet")?,
                at_row: req_field(obj, "at_row")?,
                count: req_field(obj, "count")?,
            }),
            "DeleteRows" => Ok(CollabOp::DeleteRows {
                sheet: req_field(obj, "sheet")?,
                at_row: req_field(obj, "at_row")?,
                count: req_field(obj, "count")?,
            }),
            "InsertCols" => Ok(CollabOp::InsertCols {
                sheet: req_field(obj, "sheet")?,
                at_col: req_field(obj, "at_col")?,
                count: req_field(obj, "count")?,
            }),
            "DeleteCols" => Ok(CollabOp::DeleteCols {
                sheet: req_field(obj, "sheet")?,
                at_col: req_field(obj, "at_col")?,
                count: req_field(obj, "count")?,
            }),
            "SetRowHeight" => Ok(CollabOp::SetRowHeight {
                sheet: req_field(obj, "sheet")?,
                row: req_field(obj, "row")?,
                height_pt: req_field(obj, "height_pt")?,
            }),
            "SetColWidth" => Ok(CollabOp::SetColWidth {
                sheet: req_field(obj, "sheet")?,
                col: req_field(obj, "col")?,
                width_chars: req_field(obj, "width_chars")?,
            }),
            "SetRowsHidden" => Ok(CollabOp::SetRowsHidden {
                sheet: req_field(obj, "sheet")?,
                min_row: req_field(obj, "min_row")?,
                max_row: req_field(obj, "max_row")?,
                hidden: req_field(obj, "hidden")?,
            }),
            "SetColsHidden" => Ok(CollabOp::SetColsHidden {
                sheet: req_field(obj, "sheet")?,
                min_col: req_field(obj, "min_col")?,
                max_col: req_field(obj, "max_col")?,
                hidden: req_field(obj, "hidden")?,
            }),
            "AddMerge" => Ok(CollabOp::AddMerge {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "RemoveMerge" => Ok(CollabOp::RemoveMerge {
                sheet: req_field(obj, "sheet")?,
                rect: req_field(obj, "rect")?,
            }),
            "InsertSheet" => Ok(CollabOp::InsertSheet {
                at_index: req_field(obj, "at_index")?,
                name: req_field(obj, "name")?,
            }),
            "RenameSheet" => Ok(CollabOp::RenameSheet {
                sheet: req_field(obj, "sheet")?,
                new_name: req_field(obj, "new_name")?,
            }),
            "DeleteSheet" => Ok(CollabOp::DeleteSheet {
                sheet: req_field(obj, "sheet")?,
            }),
            "UpsertDefinedName" => Ok(CollabOp::UpsertDefinedName {
                name: req_field(obj, "name")?,
                local_sheet: req_field(obj, "local_sheet")?,
                formula: req_field(obj, "formula")?,
            }),
            "DeleteDefinedName" => Ok(CollabOp::DeleteDefinedName {
                name: req_field(obj, "name")?,
                local_sheet: req_field(obj, "local_sheet")?,
            }),
            "SetCellNoteText" => Ok(CollabOp::SetCellNoteText {
                sheet: req_field(obj, "sheet")?,
                addr: req_field(obj, "addr")?,
                author: req_field(obj, "author")?,
                text: req_field(obj, "text")?,
            }),
            "Batch" => Ok(CollabOp::Batch(req_field(obj, "ops")?)),
            o => Err(format!("unknown CollabOp '{}'", o)),
        }
    }
}
