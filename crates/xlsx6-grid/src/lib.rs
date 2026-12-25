#![forbid(unsafe_code)]

//! Pure-Rust sparse coordinate grid, bitboard extent tracker, flyweight style registry,
//! ECMA-376 number/date formatter, conditional formatting model, AutoFilter, and locale collation
//! crate for `xlsx6`.
//!
//! # Quick start
//!
//! ```rust
//! use xlsx6_grid::{CellAddr, CellValue, SparseSheet, StoredCell, StyleId};
//!
//! let mut sheet = SparseSheet::new("Ledger");
//! let addr = CellAddr::from_a1("B3").expect("valid A1 address");
//! sheet.set_cell(
//!     addr,
//!     StoredCell {
//!         raw_formula: None,
//!         value: CellValue::Number(42.5),
//!         style: StyleId(0),
//!         is_spill_ghost: false,
//!     },
//! );
//! assert_eq!(sheet.get_value(addr), CellValue::Number(42.5));
//! ```

pub(crate) mod autofilter;
pub(crate) mod bit_tree;
pub(crate) mod bitgrid;
pub(crate) mod builtin_styles;
pub(crate) mod cf;
pub(crate) mod coord;
pub(crate) mod date_system;
#[doc(hidden)]
pub mod formatter;
pub(crate) mod formula_cache_store;
pub(crate) mod locale;
pub(crate) mod locale_collation;
pub(crate) mod spatial_index;
pub(crate) mod style;
pub(crate) mod table_styles_catalog;
pub(crate) mod tz;
pub(crate) mod undo_journal;
pub(crate) mod view_meta;

use std::collections::HashMap;

pub use autofilter::{
    apply_auto_filter_to_sheet, compute_auto_filter_row_order, displace_auto_filter,
    evaluate_auto_filter_row_visibility, excel_wildcard_match_case_insensitive,
    sort_sheet_rows_in_place, AutoFilterSpec, ColorFilterSpec, CustomFilterClause, CustomFilterOp,
    CustomFiltersSpec, DateGroupItem, DateGroupingLevel, DiscreteFilters, DynamicFilterSpec,
    DynamicFilterType, FilterColumnPredicate, FilterColumnSpec, SortByKind, SortConditionSpec,
    SortStateSpec, Top10FilterSpec,
};
pub use bit_tree::{
    HierBitTree64, HierBitTreeRangeIter, HierColZoneMap, SparseColBitMatrix, SuperStripeStats,
};
pub use bitgrid::{
    BitRowSegment, CalcError, CellValue, ColSpanWidth, ColZoneMap, FreezePane, PageMargins,
    PageOrientation, PageSetup, RowProps, SheetExtent, SparseSheet, StoredCell, StripeStats,
    TableSpec,
};
pub use builtin_styles::{
    all_builtin_named_cell_styles, is_date_or_time_builtin_id, lookup_builtin_num_fmt_code,
    lookup_builtin_num_fmt_code_localized, lookup_builtin_num_fmt_id,
    resolve_builtin_named_cell_style, BuiltinNamedCellStyle, BuiltinNumFmtCategory,
    BuiltinNumFmtEntry, ECMA376_BUILTIN_NUM_FMTS,
};
pub use cf::{
    all_icon_set_kinds, apply_dxf_cascade, apply_single_dxf, compute_percentile_inc,
    displace_cf_block, displace_cf_blocks, displace_rect_grid, displace_sqref, icon_descriptor,
    icon_set_arity, interpolate_argb_linear, interpolate_color_scale_2, interpolate_color_scale_3,
    resolve_color_scale_cell, resolve_data_bar_cell, resolve_icon_set_cell, AboveAverageSpec,
    CellIsOperator, CfRule, CfRuleKind, CfTextOperator, CfTimePeriod, Cfvo, CfvoType,
    ColorScaleSpec, ColorScaleStopResolved, ConditionalFormattingBlock, CustomCfIcon,
    DataBarAxisPosition, DataBarDirection, DataBarRangeBounds, DataBarSpec, DxfAlignOverride,
    DxfBorderOverride, DxfCascadeMask, DxfEdgeOverride, DxfFillOverride, DxfFontOverride, DxfId,
    DxfNumFmtOverride, DxfSpec, ExtendedCellStyle, GridRectAction, IconGlyphDescriptor,
    IconSetKind, IconSetSpec, ResolvedCfIcon, ResolvedDataBar, Sqref, Top10Spec,
};
pub use coord::{
    col_to_letters, letters_to_col, AnchorAddr, CellAddr, CellRect, GridError, PackedCoord,
    SheetId, StringId, StyleId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};
pub use date_system::{
    civil_to_unix_days, current_now_serial_with_system, serial_to_ymd_with_system,
    set_wasm_host_unix_ms, unix_days_to_civil, wasm_host_unix_ms, ymd_to_serial_with_system,
    DateSystem,
};
pub use formatter::{
    adjust_format_decimal_places, argb_to_argb_hex, argb_to_rgb_hex, build_accounting_format_code,
    build_currency_format_code, color_from_1_to_56, compile_num_fmt, format_cell_value,
    format_cell_value_with_width, format_with_compiled, indexed_palette_argb, inspect_num_fmt,
    lookup_iso_currency, lookup_windows_lcid, nearest_color_1_to_56, parse_color_bracket_token,
    parse_formatted_input, CompiledNumFmt, FormatColor, FormattedCell, IsoCurrencySpec, LcidEntry,
    NegativeDisplayStyle, NumFmtCache, NumFmtDescriptor, NumFmtEngine, ParsedInputKind,
    ParsedUserInput, ISO_4217_CURRENCIES, LEGACY_56_COLOR_ARGB, WINDOWS_LCID_CATALOG,
};
pub use formula_cache_store::{
    estimate_cell_value_bytes, estimate_entry_bytes, CacheLookup, CacheMemoryBudget,
    CacheTelemetry, CachedEvalEntry, CellCacheDelta, CowRangeSnapshot, DepGroupMask, DependencyTag,
    Epoch, EpochCacheStore, InvariantReport, RangeDiffReport, SnapshotId, SpillConflictKind,
    SpillConflictReport, SpillFootprint, SpillFootprintIndex, VolatileClass,
};
pub use locale::{CurrencyPlacement, DateOrder, GridLocaleId, LocaleSpec};
pub use locale_collation::{
    calc_error_rank, canonical_f64_order_bits, compare_natural_locale, compose_hangul_jamo,
    decompose_hangul_syllable, fold_latin_diacritics, hangul_choseong_bucket,
    normalize_japanese_halfwidth_kana, sort_strings_locale, BlankPosition, CaseFirst, CellSortKey,
    CollationLocale, CollationOptions, CollationStrength, Collator, ColumnSortSpec,
    HangulDecomposition, MultiColumnComparator, NumericCollation, SortKey, HANGUL_L_BASE,
    HANGUL_L_COUNT, HANGUL_N_COUNT, HANGUL_S_BASE, HANGUL_S_COUNT, HANGUL_S_END, HANGUL_T_BASE,
    HANGUL_T_COUNT, HANGUL_V_BASE, HANGUL_V_COUNT,
};
pub use spatial_index::{
    intersect_rect, rect_area, rect_contains_rect, union_rect, RectSpatialIndex, SheetRegionKind,
    SheetSpatialDirectory, SpatialEntry,
};
pub use style::{
    BorderEdge, BorderKind, BorderSpec, ColorSpec, FillSpec, FontSpec, HAlign, PackedXf, Style,
    StyleRegistry, ThemePalette, VAlign, DEFAULT_OFFICE_THEME_ARGB,
};
pub use table_styles_catalog::{
    all_builtin_pivot_styles, all_builtin_table_styles, lookup_builtin_table_or_pivot_style,
    resolve_table_cell_style, BuiltinTableStyleDef, TableStyleCategory, TableStyleElementKind,
    TableStyleElementSpec, TableStyleFlags,
};
pub use tz::{
    format_iso8601_in_tz, parse_iso8601_to_utc_serial, parse_tz_spec, serial_tz_to_utc,
    serial_utc_to_tz, tz_offset_minutes_at_utc_serial, DstRule, IanaTzEntry, TzSpec,
    IANA_TIMEZONES,
};
pub use undo_journal::{
    decode_columnar_snapshot, encode_columnar_snapshot, fingerprint_sheet_128, CellDelta,
    ColumnarSheetSnapshot, JournalTransaction, SheetUndoJournal,
};
pub use view_meta::{
    CalcMode, CalcPrSpec, DefinedNameRecord, HeaderFooterSpec, HyperlinkSpec, HyperlinkTarget,
    PaneQuadrant, PaneSelectionSpec, PaneState, RichTextRun, SheetKind, SheetPaneSpec,
    SheetViewSpec, SheetVisibility, WorkbookContentKind, WorkbookViewSpec,
};

/// Deduplicated Shared String Table (`xl/sharedStrings.xml`) preserving insertion index.
#[derive(Debug, Default, Clone)]
pub struct StringPool {
    entries: Vec<String>,
    lookup: HashMap<String, StringId>,
}

impl StringPool {
    pub fn intern(&mut self, text: &str) -> StringId {
        if let Some(&id) = self.lookup.get(text) {
            return id;
        }
        let id = StringId(self.entries.len() as u32);
        let owned = text.to_owned();
        self.entries.push(owned.clone());
        self.lookup.insert(owned, id);
        id
    }

    pub fn resolve(&self, id: StringId) -> Option<&str> {
        self.entries.get(id.0 as usize).map(|s| s.as_str())
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_coord_preserves_register_lexicographic_order() {
        let c1 = PackedCoord::pack(SheetId(0), 1, 2, false, false).unwrap();
        let c2 = PackedCoord::pack(SheetId(0), 1, 65, true, true).unwrap();
        let c3 = PackedCoord::pack(SheetId(0), 2, 1, false, false).unwrap();
        let c4 = PackedCoord::pack(SheetId(1), 1, 1, false, false).unwrap();
        assert!(c1 < c2 && c2 < c3 && c3 < c4);
        assert_eq!(c2.row(), 1);
        assert_eq!(c2.col(), 65);
        assert!(c2.lock_row() && c2.lock_col());
    }

    #[test]
    fn roundtrips_a1_and_anchors() {
        let a = AnchorAddr::from_a1("$XFD$1048576").unwrap();
        assert_eq!(a.addr.col, 16_384);
        assert_eq!(a.addr.row, 1_048_576);
        assert!(a.lock_col && a.lock_row);
        assert_eq!(a.to_a1(), "$XFD$1048576");
        assert_eq!(CellAddr::from_a1("AA42").unwrap().to_a1(), "AA42");
        assert!(CellAddr::from_a1("XFE1").is_err());
        assert!(CellAddr::from_a1("A0").is_err());
        assert!(CellAddr::from_a1("A1048577").is_err());
    }

    #[test]
    fn bitboard_popcnt_and_zone_map_stripes_stay_exact() {
        let mut sheet = SparseSheet::new("Ledger");
        for col in [1u16, 15, 64, 65, 128, 200] {
            sheet.set_cell(
                CellAddr::new(5, col).unwrap(),
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(col as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        assert_eq!(sheet.fast_popcnt_numeric_in_row_span(5, 1, 200).unwrap(), 6);
        assert_eq!(sheet.fast_popcnt_numeric_in_row_span(5, 10, 65).unwrap(), 3);

        for r in 1..=130u32 {
            sheet.set_cell(
                CellAddr::new(r, 3).unwrap(),
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(r as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        sheet.warm_zone_maps();
        let s0 = sheet.peek_clean_stripe(3, 0).unwrap();
        assert_eq!(s0.numeric_count, 64);
        assert_eq!(s0.min, 1.0);
        assert_eq!(s0.max, 64.0);
        assert_eq!(s0.sum, 2080.0);
    }

    #[test]
    fn flyweight_style_registry_deduplicates_packed_xf() {
        let mut reg = StyleRegistry::default();
        let s_a = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#1F497D")
            .num_fmt("$#,##0")
            .align_h(HAlign::Right);
        let s_b = s_a.clone();
        let id1 = reg.intern_style(&s_a);
        let id2 = reg.intern_style(&s_b);
        assert_eq!(id1, id2);
        assert_ne!(id1, StyleId(0));
        assert_eq!(
            reg.resolve_style(id1).unwrap().num_fmt.as_deref(),
            Some("$#,##0")
        );
    }

    #[test]
    fn empty_custom_height_spacer_rows_survive_iteration() {
        let mut sheet = SparseSheet::new("Layout");
        sheet.set_row_height(6, 18.5);
        let rows = sheet.iter_all_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, 6);
        assert!(rows[0].1.is_empty());
    }
}
