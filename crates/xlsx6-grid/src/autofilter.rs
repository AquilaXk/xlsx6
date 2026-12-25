pub mod displace;
pub mod matcher;
pub mod sort;
pub mod types;

pub use displace::displace_auto_filter;
pub use matcher::{
    apply_auto_filter_to_sheet, evaluate_auto_filter_row_visibility,
    excel_wildcard_match_case_insensitive,
};
pub use sort::{compute_auto_filter_row_order, sort_sheet_rows_in_place};
pub use types::{
    AutoFilterSpec, ColorFilterSpec, CustomFilterClause, CustomFilterOp, CustomFiltersSpec,
    DateGroupItem, DateGroupingLevel, DiscreteFilters, DynamicFilterSpec, DynamicFilterType,
    FilterColumnPredicate, FilterColumnSpec, SortByKind, SortConditionSpec, SortStateSpec,
    Top10FilterSpec,
};
