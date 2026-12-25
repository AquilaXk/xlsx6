use std::collections::BTreeMap;

use xlsx6_grid::{
    AboveAverageSpec, AutoFilterSpec, BorderEdge, BorderSpec, CalcPrSpec, CfRule, Cfvo,
    ColorFilterSpec, ColorScaleSpec, ConditionalFormattingBlock, CustomCfIcon, CustomFilterClause,
    CustomFiltersSpec, DataBarSpec, DateGroupItem, DefinedNameRecord, DiscreteFilters,
    DynamicFilterSpec, FilterColumnSpec, FontSpec, HyperlinkSpec, IconSetSpec, PageMargins,
    PageSetup, SortConditionSpec, SortStateSpec, Style, Top10FilterSpec, Top10Spec,
};

use crate::find_replace::ValueTypeMask;
use crate::goal_seek_stats::{ScenarioCellEntry, SolverConstraintSpec, SolverVariableSpec};
use crate::named_styles::NamedCellStyleEntry;
use crate::outline_print::{SheetOutlineSpec, SheetPrintLayoutSpec};
use crate::pivot_engine::{
    CalculatedPivotField, NumericBinSpec, PivotAxisField, PivotFilterField, PivotSlicerSpec,
    PivotTableSpec, PivotValueField,
};
use crate::protection_audit::{ProtectedEditRange, TextSplitMode};
use crate::sparklines_charts::{
    ChartAxisSpec, ChartSeriesSpec, ChartSpec, SparklineAxisMode, SparklineGroupSpec,
    SparklineItemSpec, SparklinePalette, TrendlineKind, TrendlineSpec,
};
use crate::{
    CellNote, CellProtectionFlags, ConsolidateOptions, DataValidationRule, FindQuery,
    GoalSeekOptions, PasteSpecialOptions, QueryDataFrame, ScenarioSpec, SheetProtectionSpec,
    SpreadsheetSolverModel, StylePatch, SubtotalSpec, TextToColumnsSpec, ThreadedReply,
    WorkbookProtectionSpec, WorkbookSanitizerPolicy,
};

use super::{req_field, req_str, JsonCodec, JsonValue};

impl JsonCodec for TextSplitMode {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            TextSplitMode::Delimited {
                delimiters,
                treat_consecutive_as_one,
                text_qualifier,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("Delimited".to_owned()));
                m.insert("delimiters".to_owned(), delimiters.to_json());
                m.insert(
                    "treat_consecutive_as_one".to_owned(),
                    treat_consecutive_as_one.to_json(),
                );
                m.insert("text_qualifier".to_owned(), text_qualifier.to_json());
            }
            TextSplitMode::FixedWidth {
                break_char_positions,
            } => {
                m.insert("type".to_owned(), JsonValue::Str("FixedWidth".to_owned()));
                m.insert(
                    "break_char_positions".to_owned(),
                    break_char_positions.to_json(),
                );
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Delimited" => Ok(TextSplitMode::Delimited {
                delimiters: req_field(obj, "delimiters")?,
                treat_consecutive_as_one: req_field(obj, "treat_consecutive_as_one")?,
                text_qualifier: req_field(obj, "text_qualifier")?,
            }),
            "FixedWidth" => Ok(TextSplitMode::FixedWidth {
                break_char_positions: req_field(obj, "break_char_positions")?,
            }),
            o => Err(format!("unknown TextSplitMode '{}'", o)),
        }
    }
}

impl JsonCodec for SparklineAxisMode {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            SparklineAxisMode::Individual => {
                m.insert("type".to_owned(), JsonValue::Str("Individual".to_owned()));
            }
            SparklineAxisMode::Group => {
                m.insert("type".to_owned(), JsonValue::Str("Group".to_owned()));
            }
            SparklineAxisMode::Custom(x) => {
                m.insert("type".to_owned(), JsonValue::Str("Custom".to_owned()));
                m.insert("val".to_owned(), x.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Individual" => Ok(SparklineAxisMode::Individual),
            "Group" => Ok(SparklineAxisMode::Group),
            "Custom" => Ok(SparklineAxisMode::Custom(req_field(obj, "val")?)),
            o => Err(format!("unknown SparklineAxisMode '{}'", o)),
        }
    }
}

impl JsonCodec for TrendlineKind {
    fn to_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        match self {
            TrendlineKind::Linear => {
                m.insert("type".to_owned(), JsonValue::Str("Linear".to_owned()));
            }
            TrendlineKind::Exponential => {
                m.insert("type".to_owned(), JsonValue::Str("Exponential".to_owned()));
            }
            TrendlineKind::Logarithmic => {
                m.insert("type".to_owned(), JsonValue::Str("Logarithmic".to_owned()));
            }
            TrendlineKind::Power => {
                m.insert("type".to_owned(), JsonValue::Str("Power".to_owned()));
            }
            TrendlineKind::Polynomial { degree } => {
                m.insert("type".to_owned(), JsonValue::Str("Polynomial".to_owned()));
                m.insert("degree".to_owned(), degree.to_json());
            }
            TrendlineKind::MovingAverage { period } => {
                m.insert(
                    "type".to_owned(),
                    JsonValue::Str("MovingAverage".to_owned()),
                );
                m.insert("period".to_owned(), period.to_json());
            }
        }
        JsonValue::Object(m)
    }
    fn from_json(v: &JsonValue) -> Result<Self, String> {
        let obj = v.as_obj()?;
        match req_str(obj, "type")? {
            "Linear" => Ok(TrendlineKind::Linear),
            "Exponential" => Ok(TrendlineKind::Exponential),
            "Logarithmic" => Ok(TrendlineKind::Logarithmic),
            "Power" => Ok(TrendlineKind::Power),
            "Polynomial" => Ok(TrendlineKind::Polynomial {
                degree: req_field(obj, "degree")?,
            }),
            "MovingAverage" => Ok(TrendlineKind::MovingAverage {
                period: req_field(obj, "period")?,
            }),
            o => Err(format!("unknown TrendlineKind '{}'", o)),
        }
    }
}

// Structs
impl_struct_json!(PageMargins {
    left,
    right,
    top,
    bottom,
    header,
    footer
});
impl_struct_json!(PageSetup {
    orientation,
    paper_size,
    fit_to_page,
    fit_to_width,
    fit_to_height
});
impl_struct_json!(FontSpec {
    name,
    size_half_pt,
    bold,
    italic,
    underline,
    strike,
    color
});
impl_struct_json!(BorderEdge { kind, color });
impl_struct_json!(BorderSpec {
    left,
    right,
    top,
    bottom
});
impl_struct_json!(Style {
    font,
    fill,
    border,
    num_fmt,
    h_align,
    v_align,
    wrap_text,
    indent
});
impl_struct_json!(CalcPrSpec {
    calc_id,
    calc_mode,
    full_calc_on_load,
    iterate,
    iterate_count,
    iterate_delta,
    force_full_calc
});
impl_struct_json!(DefinedNameRecord {
    name,
    local_sheet_id,
    formula,
    hidden,
    comment
});
impl_struct_json!(HyperlinkSpec {
    range,
    target,
    location_fragment,
    display,
    tooltip,
    uid
});
impl_struct_json!(Cfvo { kind, val, gte });
impl_struct_json!(ColorScaleSpec { cfvos, colors });
impl_struct_json!(DataBarSpec {
    min_cfvo,
    max_cfvo,
    fill_color,
    border_color,
    negative_fill_color,
    negative_border_color,
    axis_color,
    min_length_pct,
    max_length_pct,
    show_value,
    gradient,
    border,
    negative_fill_same_as_positive,
    negative_border_same_as_positive,
    direction,
    axis_position,
    x14_id
});
impl_struct_json!(CustomCfIcon { icon_set, icon_id });
impl_struct_json!(IconSetSpec {
    set,
    cfvos,
    show_value,
    reverse,
    custom_icons
});
impl_struct_json!(Top10Spec {
    rank,
    percent,
    bottom
});
impl_struct_json!(AboveAverageSpec {
    above,
    equal_average,
    std_dev
});
impl_struct_json!(CfRule {
    kind,
    dxf_id,
    priority,
    stop_if_true,
    guid
});
impl_struct_json!(ConditionalFormattingBlock {
    sqref,
    rules,
    is_x14_only
});
impl_struct_json!(DateGroupItem {
    grouping,
    year,
    month,
    day,
    hour,
    minute,
    second
});
impl_struct_json!(DiscreteFilters {
    blank,
    values,
    date_groups
});
impl_struct_json!(CustomFilterClause { operator, val });
impl_struct_json!(CustomFiltersSpec { and_join, clauses });
impl_struct_json!(DynamicFilterSpec { kind, val, max_val });
impl_struct_json!(Top10FilterSpec {
    top,
    percent,
    val,
    filter_val
});
impl_struct_json!(ColorFilterSpec { dxf_id, cell_color });
impl_struct_json!(FilterColumnSpec {
    col_id,
    hidden_button,
    show_button,
    predicate
});
impl_struct_json!(SortConditionSpec {
    range,
    descending,
    sort_by,
    dxf_id,
    icon_set,
    icon_id,
    custom_list
});
impl_struct_json!(SortStateSpec {
    range,
    case_sensitive,
    column_sort,
    conditions
});
impl_struct_json!(AutoFilterSpec {
    range,
    filter_mode,
    columns,
    sort_state,
    uid
});
impl_struct_json!(PasteSpecialOptions {
    mode,
    math_op,
    skip_blanks,
    transpose
});
impl_struct_json!(StylePatch {
    font_name,
    font_size_pt,
    bold,
    italic,
    underline,
    strike,
    font_color,
    fill,
    num_fmt,
    h_align,
    v_align,
    wrap_text,
    indent
});
impl_struct_json!(ConsolidateOptions {
    function,
    use_top_row_labels,
    use_left_column_labels
});
impl_struct_json!(SubtotalSpec {
    group_by_col_offset,
    function,
    target_col_offsets,
    ignore_hidden_rows,
    summary_below_data,
    include_grand_total
});
impl_struct_json!(FindQuery {
    pattern,
    target,
    scope,
    direction,
    match_mode,
    case_sensitive,
    skip_hidden_rows_and_cols,
    numeric_tolerance
});
impl_struct_json!(ValueTypeMask {
    numbers,
    text,
    logicals,
    errors
});
impl_struct_json!(GoalSeekOptions {
    max_iterations,
    tolerance,
    initial_step,
    lower_bound,
    upper_bound,
    commit_solution
});
impl_struct_json!(ScenarioCellEntry { sheet, addr, value });
impl_struct_json!(ScenarioSpec {
    name,
    author,
    comment,
    locked,
    hidden,
    changing_cells
});
impl_struct_json!(SolverVariableSpec {
    sheet,
    addr,
    domain,
    lower_bound,
    upper_bound
});
impl_struct_json!(SolverConstraintSpec {
    lhs_sheet,
    lhs_addr,
    relation,
    rhs_constant,
    rhs_cell
});
impl_struct_json!(SpreadsheetSolverModel {
    objective_sheet,
    objective_addr,
    objective_kind,
    variables,
    constraints,
    max_iterations,
    tolerance,
    commit_solution
});
impl_struct_json!(NamedCellStyleEntry {
    name,
    builtin_id,
    style
});
impl_struct_json!(SheetOutlineSpec {
    summary_below,
    summary_right,
    row_levels,
    row_collapsed,
    col_levels,
    col_collapsed
});
impl_struct_json!(SheetPrintLayoutSpec {
    print_area,
    repeat_rows,
    repeat_cols,
    manual_row_breaks,
    manual_col_breaks
});
impl_struct_json!(NumericBinSpec { start, end, step });
impl_struct_json!(PivotAxisField {
    field_name,
    caption,
    sort_mode,
    bucketing,
    allowed_items,
    show_subtotals,
    top_n_by_value
});
impl_struct_json!(PivotFilterField {
    field_name,
    selected_items
});
impl_struct_json!(PivotValueField {
    field_name,
    caption,
    summary_fn,
    show_values_as,
    num_fmt
});
impl_struct_json!(CalculatedPivotField {
    name,
    formula,
    num_fmt
});
impl_struct_json!(PivotSlicerSpec {
    name,
    field_name,
    active_items,
    linked_pivots
});
impl_struct_json!(PivotTableSpec {
    name,
    source,
    target_sheet,
    target_top_left,
    row_fields,
    col_fields,
    filter_fields,
    value_fields,
    calculated_fields,
    layout_form,
    show_row_grand_totals,
    show_col_grand_totals,
    style_name,
    empty_cell_display
});
impl_struct_json!(QueryDataFrame {
    columns,
    col_types,
    rows
});
impl_struct_json!(CellProtectionFlags {
    locked,
    formula_hidden
});
impl_struct_json!(ProtectedEditRange {
    title,
    rect,
    password_hash_xor16
});
impl_struct_json!(SheetProtectionSpec {
    enabled,
    legacy_password_hash,
    agile_sha256_salt,
    agile_sha256_spin_count,
    agile_sha256_digest,
    select_locked_cells,
    select_unlocked_cells,
    format_cells,
    format_columns,
    format_rows,
    insert_columns,
    insert_rows,
    insert_hyperlinks,
    delete_columns,
    delete_rows,
    sort,
    auto_filter,
    pivot_tables,
    objects,
    scenarios,
    allow_edit_ranges
});
impl_struct_json!(WorkbookProtectionSpec {
    lock_structure,
    lock_windows,
    legacy_password_hash
});
impl_struct_json!(TextToColumnsSpec {
    mode,
    column_formats
});
impl_struct_json!(WorkbookSanitizerPolicy {
    redact_emails,
    redact_credit_cards_luhn,
    redact_phone_numbers,
    purge_hidden_sheets,
    purge_cell_notes,
    strategy
});
impl_struct_json!(SparklinePalette {
    series_argb,
    negative_argb,
    axis_argb,
    markers_argb,
    first_argb,
    last_argb,
    high_argb,
    low_argb
});
impl_struct_json!(SparklineItemSpec {
    data_sheet,
    data_rect,
    location
});
impl_struct_json!(SparklineGroupSpec {
    uid,
    kind,
    empty_mode,
    min_axis_mode,
    max_axis_mode,
    line_weight_pt,
    show_markers,
    show_high,
    show_low,
    show_first,
    show_last,
    show_negative,
    display_x_axis,
    display_hidden,
    right_to_left,
    date_axis_rect,
    palette,
    items
});
impl_struct_json!(TrendlineSpec {
    kind,
    forward_periods,
    backward_periods,
    display_equation,
    display_r_squared,
    stroke_argb
});
impl_struct_json!(ChartAxisSpec {
    title,
    scale,
    min_override,
    max_override,
    major_unit_override,
    show_major_gridlines,
    num_fmt
});
impl_struct_json!(ChartSeriesSpec {
    name,
    categories_range,
    values_range,
    x_values_range,
    color,
    show_data_labels,
    trendline
});
impl_struct_json!(ChartSpec {
    id,
    title,
    kind,
    anchor_sheet,
    anchor_rect,
    width_px,
    height_px,
    x_axis,
    y_axis,
    legend,
    series
});
impl_struct_json!(DataValidationRule {
    sqref,
    kind,
    operator,
    formula1,
    formula2,
    allow_blank,
    show_dropdown,
    show_input_message,
    show_error_message,
    error_style,
    prompt_title,
    prompt_body,
    error_title,
    error_body
});
impl_struct_json!(ThreadedReply {
    author,
    text,
    created_utc_serial
});
impl_struct_json!(CellNote {
    author,
    text,
    created_utc_serial,
    resolved,
    replies
});
