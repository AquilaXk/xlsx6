use crate::autofilter::AutoFilterSpec;
use crate::bit_tree::{HierBitTree64, HierColZoneMap};
use crate::cf::ConditionalFormattingBlock;
use crate::coord::{CellAddr, CellRect, SheetId, StyleId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};
use crate::style::ColorSpec;
use crate::view_meta::{
    HeaderFooterSpec, HyperlinkSpec, RichTextRun, SheetViewSpec, SheetVisibility,
};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CalcError {
    DivZero,
    Value,
    Ref,
    Name,
    Num,
    NotAvailable,
    Cycle,
    Spill,
    Calc,
    Null,
    Blocked,
    Connect,
}

impl CalcError {
    pub fn as_excel_str(self) -> &'static str {
        match self {
            CalcError::DivZero => "#DIV/0!",
            CalcError::Value => "#VALUE!",
            CalcError::Ref => "#REF!",
            CalcError::Name => "#NAME?",
            CalcError::Num => "#NUM!",
            CalcError::NotAvailable => "#N/A",
            CalcError::Cycle => "#CYCLE!",
            CalcError::Spill => "#SPILL!",
            CalcError::Calc => "#CALC!",
            CalcError::Null => "#NULL!",
            CalcError::Blocked => "#BLOCKED!",
            CalcError::Connect => "#CONNECT!",
        }
    }

    pub fn from_excel_str(s: &str) -> Option<Self> {
        match s {
            "#DIV/0!" => Some(CalcError::DivZero),
            "#VALUE!" => Some(CalcError::Value),
            "#REF!" => Some(CalcError::Ref),
            "#NAME?" => Some(CalcError::Name),
            "#NUM!" => Some(CalcError::Num),
            "#N/A" => Some(CalcError::NotAvailable),
            "#CYCLE!" => Some(CalcError::Cycle),
            "#SPILL!" => Some(CalcError::Spill),
            "#CALC!" => Some(CalcError::Calc),
            "#NULL!" => Some(CalcError::Null),
            "#BLOCKED!" => Some(CalcError::Blocked),
            "#CONNECT!" => Some(CalcError::Connect),
            _ => None,
        }
    }
}

impl std::fmt::Display for CalcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_excel_str())
    }
}

impl std::error::Error for CalcError {}

#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(CalcError),
}

impl CellValue {
    #[inline]
    pub fn is_blank(&self) -> bool {
        matches!(self, CellValue::Blank)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredCell {
    pub raw_formula: Option<String>,
    pub value: CellValue,
    pub style: StyleId,
    pub is_spill_ghost: bool,
}

impl Default for StoredCell {
    fn default() -> Self {
        Self {
            raw_formula: None,
            value: CellValue::Blank,
            style: StyleId(0),
            is_spill_ghost: false,
        }
    }
}

/// 64-column bitboard segment tracking cell occupancy, numeric fast-path bits, formula bits, and error bits.
/// Enables `POPCNT` (`count_ones()`) and `TZCNT` (`trailing_zeros()`) range traversal without scanning empty slots.
#[derive(Debug, Clone)]
pub struct BitRowSegment {
    pub present_mask: u64,
    pub numeric_mask: u64,
    pub error_mask: u64,
    pub formula_mask: u64,
    pub spill_ghost_mask: u64,
    slots: Vec<(u8, StoredCell)>,
}

impl Default for BitRowSegment {
    fn default() -> Self {
        Self::new()
    }
}

impl BitRowSegment {
    pub fn new() -> Self {
        Self {
            present_mask: 0,
            numeric_mask: 0,
            error_mask: 0,
            formula_mask: 0,
            spill_ghost_mask: 0,
            slots: Vec::new(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.present_mask == 0
    }

    #[inline]
    pub fn get(&self, bit_idx: u8) -> Option<&StoredCell> {
        let bit = 1u64 << bit_idx;
        if (self.present_mask & bit) == 0 {
            return None;
        }
        let rank = (self.present_mask & (bit - 1)).count_ones() as usize;
        self.slots.get(rank).map(|(_, c)| c)
    }

    pub fn set(&mut self, bit_idx: u8, cell: StoredCell) {
        let bit = 1u64 << bit_idx;
        let is_num = matches!(cell.value, CellValue::Number(_));
        let is_err = matches!(cell.value, CellValue::Error(_));
        let is_f = cell.raw_formula.is_some();
        let is_ghost = cell.is_spill_ghost;

        let rank = (self.present_mask & (bit - 1)).count_ones() as usize;
        if (self.present_mask & bit) != 0 {
            self.slots[rank] = (bit_idx, cell);
        } else {
            self.slots.insert(rank, (bit_idx, cell));
            self.present_mask |= bit;
        }
        if is_num {
            self.numeric_mask |= bit;
        } else {
            self.numeric_mask &= !bit;
        }
        if is_err {
            self.error_mask |= bit;
        } else {
            self.error_mask &= !bit;
        }
        if is_f {
            self.formula_mask |= bit;
        } else {
            self.formula_mask &= !bit;
            self.spill_ghost_mask &= !bit;
        }
        if is_ghost {
            self.spill_ghost_mask |= bit;
        } else {
            self.spill_ghost_mask &= !bit;
        }
    }

    pub fn remove(&mut self, bit_idx: u8) -> Option<StoredCell> {
        let bit = 1u64 << bit_idx;
        if (self.present_mask & bit) == 0 {
            return None;
        }
        let rank = (self.present_mask & (bit - 1)).count_ones() as usize;
        self.present_mask &= !bit;
        self.numeric_mask &= !bit;
        self.error_mask &= !bit;
        self.formula_mask &= !bit;
        self.spill_ghost_mask &= !bit;
        Some(self.slots.remove(rank).1)
    }

    #[inline]
    pub fn slots(&self) -> &[(u8, StoredCell)] {
        &self.slots
    }
}

/// 64-row vertical stripe Zone-Map summary enabling O(N/64) column aggregation and predicate pushdown pruning.
#[derive(Debug, Clone, Copy)]
pub struct StripeStats {
    pub numeric_count: u16,
    pub non_blank_count: u16,
    pub first_error: Option<CalcError>,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
}

impl Default for StripeStats {
    fn default() -> Self {
        Self {
            numeric_count: 0,
            non_blank_count: 0,
            first_error: None,
            sum: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ColZoneMap {
    stripes: BTreeMap<u32, StripeStats>,
    dirty_stripes: BTreeMap<u32, bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RowProps {
    pub height: Option<f64>,
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColSpanWidth {
    pub min_col: u16,
    pub max_col: u16,
    pub width: f64,
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreezePane {
    pub top_left_cell: CellAddr,
    pub x_split: u16,
    pub y_split: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageMargins {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub header: f64,
    pub footer: f64,
}

impl Default for PageMargins {
    fn default() -> Self {
        Self {
            left: 0.75,
            right: 0.75,
            top: 1.0,
            bottom: 1.0,
            header: 0.5,
            footer: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOrientation {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSetup {
    pub orientation: PageOrientation,
    pub paper_size: u16,
    pub fit_to_page: bool,
    pub fit_to_width: u16,
    pub fit_to_height: u16,
}

impl PageSetup {
    pub fn landscape_fit_one_page() -> Self {
        Self {
            orientation: PageOrientation::Landscape,
            paper_size: 1,
            fit_to_page: true,
            fit_to_width: 1,
            fit_to_height: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetExtent {
    pub min_row: u32,
    pub max_row: u32,
    pub min_col: u16,
    pub max_col: u16,
}

/// Bitboard-segmented sparse worksheet with 64-row vertical Zone-Map indexes and full OOXML layout metadata.
#[derive(Debug, Clone)]
pub struct SparseSheet {
    pub name: String,
    rows: BTreeMap<u32, BTreeMap<u16, BitRowSegment>>,
    zone_maps: HashMap<u16, ColZoneMap>,
    pub row_props: BTreeMap<u32, RowProps>,
    pub row_styles: BTreeMap<u32, StyleId>,
    pub col_widths: Vec<ColSpanWidth>,
    pub col_style_spans: Vec<(u16, u16, StyleId)>,
    pub merges: Vec<CellRect>,
    pub show_grid_lines: bool,
    pub base_col_width: u8,
    pub default_row_height: f64,
    pub default_col_width: Option<f64>,
    pub freeze_pane: Option<FreezePane>,
    pub page_margins: PageMargins,
    pub page_setup: Option<PageSetup>,
    pub page_scale_pct: Option<u16>,
    pub active_filter_rects: Vec<CellRect>,
    pub conditional_formats: Vec<ConditionalFormattingBlock>,
    pub auto_filter: Option<AutoFilterSpec>,
    pub visibility: SheetVisibility,
    pub kind: crate::view_meta::SheetKind,
    pub ooxml_part_path: Option<String>,
    pub tab_color: Option<ColorSpec>,
    pub sheet_view: SheetViewSpec,
    pub hyperlinks: Vec<HyperlinkSpec>,
    pub header_footer: Option<HeaderFooterSpec>,
    pub rich_cells: BTreeMap<(u32, u16), Vec<RichTextRun>>,
    pub phonetic_cells: BTreeMap<(u32, u16), String>,
    rows_extent: Option<SheetExtent>,
    populated_rows_tree: HierBitTree64,
    hier_zone_maps: HashMap<u16, HierColZoneMap>,
    manual_hidden_stripes: BTreeMap<u32, u64>,
    filter_hidden_stripes: BTreeMap<u32, u64>,
    print_options: (bool, bool, bool, bool),
}

impl SparseSheet {
    pub fn new(name: impl Into<String>) -> Self {
        Self::new_with_kind(name, crate::view_meta::SheetKind::Worksheet)
    }

    pub fn new_with_kind(name: impl Into<String>, kind: crate::view_meta::SheetKind) -> Self {
        Self {
            name: name.into(),
            rows: BTreeMap::new(),
            zone_maps: HashMap::new(),
            row_props: BTreeMap::new(),
            row_styles: BTreeMap::new(),
            col_widths: Vec::new(),
            col_style_spans: Vec::new(),
            merges: Vec::new(),
            show_grid_lines: true,
            base_col_width: 8,
            default_row_height: 15.0,
            default_col_width: None,
            freeze_pane: None,
            page_margins: PageMargins::default(),
            page_setup: None,
            page_scale_pct: None,
            active_filter_rects: Vec::new(),
            conditional_formats: Vec::new(),
            auto_filter: None,
            visibility: SheetVisibility::Visible,
            kind,
            ooxml_part_path: None,
            tab_color: None,
            sheet_view: SheetViewSpec::default(),
            hyperlinks: Vec::new(),
            header_footer: None,
            rich_cells: BTreeMap::new(),
            phonetic_cells: BTreeMap::new(),
            rows_extent: None,
            populated_rows_tree: HierBitTree64::new(),
            hier_zone_maps: HashMap::new(),
            manual_hidden_stripes: BTreeMap::new(),
            filter_hidden_stripes: BTreeMap::new(),
            print_options: (false, false, false, false),
        }
    }

    #[doc(hidden)]
    #[inline]
    pub fn print_options_flags(&self) -> (bool, bool, bool, bool) {
        self.print_options
    }

    #[doc(hidden)]
    #[inline]
    pub fn set_print_options_flags(
        &mut self,
        grid_lines: bool,
        headings: bool,
        horizontal_centered: bool,
        vertical_centered: bool,
    ) {
        self.print_options = (grid_lines, headings, horizontal_centered, vertical_centered);
    }

    #[inline]
    fn seg_and_bit(col: u16) -> (u16, u8) {
        let c0 = col.saturating_sub(1);
        (c0 >> 6, (c0 & 63) as u8)
    }

    #[inline]
    fn stripe_id(row: u32) -> u32 {
        row.saturating_sub(1) >> 6
    }

    fn recompute_rows_extent(&mut self) {
        let mut min_row = u32::MAX;
        let mut max_row = 0u32;
        let mut min_col = u16::MAX;
        let mut max_col = 0u16;
        for (&r, segs) in &self.rows {
            min_row = min_row.min(r);
            max_row = max_row.max(r);
            if let Some((&first_seg, seg)) = segs.iter().next() {
                let first_bit = seg.present_mask.trailing_zeros() as u16;
                min_col = min_col.min((first_seg << 6) + first_bit + 1);
            }
            if let Some((&last_seg, seg)) = segs.iter().next_back() {
                let last_bit = (63 - seg.present_mask.leading_zeros()) as u16;
                max_col = max_col.max((last_seg << 6) + last_bit + 1);
            }
        }
        self.rows_extent = if max_row == 0 {
            None
        } else {
            Some(SheetExtent {
                min_row,
                max_row,
                min_col,
                max_col,
            })
        };
    }

    fn mark_zone_dirty(&mut self, row: u32, col: u16) {
        let stripe = Self::stripe_id(row);
        self.zone_maps
            .entry(col)
            .or_default()
            .dirty_stripes
            .insert(stripe, true);
        self.hier_zone_maps
            .entry(col)
            .or_default()
            .mark_stripe_dirty(stripe);
    }

    /// O(1) hierarchical 64-bit bitset tree of populated rows.
    #[inline]
    pub fn populated_rows_tree(&self) -> &HierBitTree64 {
        &self.populated_rows_tree
    }

    /// Finds the next populated 1-based row `>= start_row` in O(1) via TZCNT.
    #[inline]
    pub fn next_populated_row(&self, start_row: u32) -> Option<u32> {
        self.populated_rows_tree.next_set_from(start_row)
    }

    /// Finds the previous populated 1-based row `<= end_row` in O(1) via LZCNT.
    #[inline]
    pub fn prev_populated_row(&self, end_row: u32) -> Option<u32> {
        self.populated_rows_tree.prev_set_from(end_row)
    }

    /// Returns the hierarchical 2-tier Zone-Map for column `col`.
    #[inline]
    pub fn hier_zone_map(&self, col: u16) -> Option<&HierColZoneMap> {
        self.hier_zone_maps.get(&col)
    }

    pub fn get(&self, addr: CellAddr) -> Option<&StoredCell> {
        if addr.row == 0 || addr.row > EXCEL_MAX_ROWS || addr.col == 0 || addr.col > EXCEL_MAX_COLS
        {
            return None;
        }
        let (seg_id, bit) = Self::seg_and_bit(addr.col);
        self.rows
            .get(&addr.row)
            .and_then(|segs| segs.get(&seg_id))
            .and_then(|seg| seg.get(bit))
    }

    pub fn get_value(&self, addr: CellAddr) -> CellValue {
        self.get(addr)
            .map(|c| c.value.clone())
            .unwrap_or(CellValue::Blank)
    }

    /// Resolves the ECMA-376 cascading style ID for `addr`: explicit cell `s` -> row `s` -> column `style` -> `StyleId(0)`.
    pub fn effective_cell_style_id(&self, addr: CellAddr) -> StyleId {
        if let Some(cell) = self.get(addr) {
            if cell.style != StyleId(0) {
                return cell.style;
            }
        }
        if let Some(&rs) = self.row_styles.get(&addr.row) {
            if rs != StyleId(0) {
                return rs;
            }
        }
        for &(min_c, max_c, cs) in self.col_style_spans.iter().rev() {
            if addr.col >= min_c && addr.col <= max_c && cs != StyleId(0) {
                return cs;
            }
        }
        StyleId(0)
    }

    pub fn set_cell(&mut self, addr: CellAddr, cell: StoredCell) {
        if addr.row == 0 || addr.row > EXCEL_MAX_ROWS || addr.col == 0 || addr.col > EXCEL_MAX_COLS
        {
            return;
        }
        if cell.raw_formula.is_none() && cell.value.is_blank() && cell.style == StyleId(0) {
            self.clear_cell(addr);
            return;
        }
        let (seg_id, bit) = Self::seg_and_bit(addr.col);
        self.rows
            .entry(addr.row)
            .or_default()
            .entry(seg_id)
            .or_default()
            .set(bit, cell);
        self.populated_rows_tree.insert(addr.row);
        self.rows_extent = Some(match self.rows_extent {
            Some(ext) => SheetExtent {
                min_row: ext.min_row.min(addr.row),
                max_row: ext.max_row.max(addr.row),
                min_col: ext.min_col.min(addr.col),
                max_col: ext.max_col.max(addr.col),
            },
            None => SheetExtent {
                min_row: addr.row,
                max_row: addr.row,
                min_col: addr.col,
                max_col: addr.col,
            },
        });
        self.mark_zone_dirty(addr.row, addr.col);
    }

    pub fn clear_cell(&mut self, addr: CellAddr) -> Option<StoredCell> {
        if addr.row == 0 || addr.row > EXCEL_MAX_ROWS || addr.col == 0 || addr.col > EXCEL_MAX_COLS
        {
            return None;
        }
        let (seg_id, bit) = Self::seg_and_bit(addr.col);
        let mut removed = None;
        let mut drop_seg = false;
        let mut drop_row = false;
        if let Some(segs) = self.rows.get_mut(&addr.row) {
            if let Some(seg) = segs.get_mut(&seg_id) {
                removed = seg.remove(bit);
                drop_seg = seg.is_empty();
            }
            if drop_seg {
                segs.remove(&seg_id);
            }
            drop_row = segs.is_empty();
        }
        if drop_row {
            self.rows.remove(&addr.row);
            self.populated_rows_tree.remove(addr.row);
        }
        if removed.is_some() {
            self.phonetic_cells.remove(&(addr.row, addr.col));
            if let Some(ext) = self.rows_extent {
                if addr.row == ext.min_row
                    || addr.row == ext.max_row
                    || addr.col == ext.min_col
                    || addr.col == ext.max_col
                {
                    self.recompute_rows_extent();
                }
            }
            self.mark_zone_dirty(addr.row, addr.col);
        }
        removed
    }

    pub fn set_row_height(&mut self, row: u32, height_pt: f64) {
        if (1..=EXCEL_MAX_ROWS).contains(&row) {
            self.row_props.entry(row).or_default().height = Some(height_pt);
        }
    }

    pub fn set_col_width(&mut self, min_col: u16, max_col: u16, width: f64) {
        let (lo, hi) = (min_col.min(max_col), min_col.max(max_col));
        if lo == 0 || hi > EXCEL_MAX_COLS {
            return;
        }
        self.col_widths.retain(|w| w.max_col < lo || w.min_col > hi);
        self.col_widths.push(ColSpanWidth {
            min_col: lo,
            max_col: hi,
            width,
            hidden: false,
        });
        self.col_widths.sort_by_key(|w| w.min_col);
    }

    pub fn add_merge(&mut self, rect: CellRect) -> bool {
        if rect.min_row == rect.max_row && rect.min_col == rect.max_col {
            return false;
        }
        if self.merges.iter().any(|m| m.intersects(rect)) {
            return false;
        }
        self.merges.push(rect);
        true
    }

    pub fn populated_count(&self) -> usize {
        self.rows
            .values()
            .flat_map(|segs| segs.values())
            .map(|seg| seg.present_mask.count_ones() as usize)
            .sum()
    }

    pub fn extent(&self) -> Option<SheetExtent> {
        let mut acc = self.rows_extent;
        for &m in &self.merges {
            acc = Some(match acc {
                Some(ext) => SheetExtent {
                    min_row: ext.min_row.min(m.min_row),
                    max_row: ext.max_row.max(m.max_row),
                    min_col: ext.min_col.min(m.min_col),
                    max_col: ext.max_col.max(m.max_col),
                },
                None => SheetExtent {
                    min_row: m.min_row,
                    max_row: m.max_row,
                    min_col: m.min_col,
                    max_col: m.max_col,
                },
            });
        }
        acc
    }

    /// Bitmask-accelerated range scan using `present_mask & window_mask` and `TZCNT` (`trailing_zeros`).
    pub fn iter_populated_in_rect(
        &self,
        r1: u32,
        c1: u16,
        r2: u32,
        c2: u16,
    ) -> Vec<(CellAddr, &StoredCell)> {
        let (lo_r, hi_r) = (r1.min(r2), r1.max(r2));
        let (lo_c, hi_c) = (c1.min(c2), c1.max(c2));
        let lo_seg = (lo_c - 1) >> 6;
        let hi_seg = (hi_c - 1) >> 6;

        let mut out = Vec::new();
        for (&r, segs) in self.rows.range(lo_r..=hi_r) {
            for (&seg_id, seg) in segs.range(lo_seg..=hi_seg) {
                let window_mask = segment_window_mask(seg_id, lo_c, hi_c);
                let mut active = seg.present_mask & window_mask;
                while active != 0 {
                    let bit = active.trailing_zeros() as u8;
                    active &= active - 1;
                    if let Some(cell) = seg.get(bit) {
                        out.push((
                            CellAddr {
                                row: r,
                                col: (seg_id << 6) + (bit as u16) + 1,
                            },
                            cell,
                        ));
                    }
                }
            }
        }
        out
    }

    /// Counts numeric cells inside `[r1..=r2, c1..=c2]` using 64-bit hardware `POPCNT` (`count_ones()`)
    /// without inspecting individual `StoredCell` payloads when `error_mask == 0`.
    pub fn fast_popcnt_numeric_in_row_span(
        &self,
        row: u32,
        c1: u16,
        c2: u16,
    ) -> Result<u32, CalcError> {
        let (lo_c, hi_c) = (c1.min(c2), c1.max(c2));
        let segs = match self.rows.get(&row) {
            Some(s) => s,
            None => return Ok(0),
        };
        let lo_seg = (lo_c - 1) >> 6;
        let hi_seg = (hi_c - 1) >> 6;
        let mut count = 0u32;
        for (&seg_id, seg) in segs.range(lo_seg..=hi_seg) {
            let win = segment_window_mask(seg_id, lo_c, hi_c);
            let err_bits = seg.error_mask & win;
            if err_bits != 0 {
                let bit = err_bits.trailing_zeros() as u8;
                if let Some(StoredCell {
                    value: CellValue::Error(e),
                    ..
                }) = seg.get(bit)
                {
                    return Err(*e);
                }
            }
            count += (seg.numeric_mask & win).count_ones();
        }
        Ok(count)
    }

    /// Materializes or reads cached 64-row `StripeStats` for column `col` and stripe `stripe_idx`.
    pub fn column_stripe_stats(&mut self, col: u16, stripe_idx: u32) -> StripeStats {
        let needs_rebuild = self
            .zone_maps
            .get(&col)
            .map(|zm| {
                zm.dirty_stripes.contains_key(&stripe_idx) || !zm.stripes.contains_key(&stripe_idx)
            })
            .unwrap_or(true);

        if !needs_rebuild {
            return self
                .zone_maps
                .get(&col)
                .and_then(|zm| zm.stripes.get(&stripe_idx).copied())
                .unwrap_or_default();
        }

        let r_start = (stripe_idx << 6) + 1;
        let r_end = (r_start + 63).min(EXCEL_MAX_ROWS);
        let (seg_id, bit) = Self::seg_and_bit(col);
        let mut stats = StripeStats::default();

        for (_, segs) in self.rows.range(r_start..=r_end) {
            if let Some(seg) = segs.get(&seg_id) {
                if let Some(cell) = seg.get(bit) {
                    if !cell.value.is_blank() {
                        stats.non_blank_count += 1;
                    }
                    match &cell.value {
                        CellValue::Number(n) => {
                            stats.numeric_count += 1;
                            stats.sum += *n;
                            if *n < stats.min {
                                stats.min = *n;
                            }
                            if *n > stats.max {
                                stats.max = *n;
                            }
                        }
                        CellValue::Error(e) if stats.first_error.is_none() => {
                            stats.first_error = Some(*e);
                        }
                        _ => {}
                    }
                }
            }
        }

        let zm = self.zone_maps.entry(col).or_default();
        zm.dirty_stripes.remove(&stripe_idx);
        zm.stripes.insert(stripe_idx, stats);
        self.hier_zone_maps
            .entry(col)
            .or_default()
            .update_stripe(stripe_idx, stats);
        stats
    }

    /// Read-only snapshot access to clean cached `StripeStats` without mutating `&self`.
    pub fn peek_clean_stripe(&self, col: u16, stripe_idx: u32) -> Option<StripeStats> {
        let zm = self.zone_maps.get(&col)?;
        if zm.dirty_stripes.contains_key(&stripe_idx) {
            return None;
        }
        zm.stripes.get(&stripe_idx).copied()
    }

    /// Warms all dirty Zone-Map stripes across populated columns before a recalculation epoch.
    pub fn warm_zone_maps(&mut self) {
        let ext = match self.extent() {
            Some(e) => e,
            None => return,
        };
        let min_stripe = Self::stripe_id(ext.min_row);
        let max_stripe = Self::stripe_id(ext.max_row);
        let dirty_cols: Vec<u16> = self
            .zone_maps
            .iter()
            .filter_map(|(&col, zm)| {
                if !zm.dirty_stripes.is_empty() {
                    Some(col)
                } else {
                    None
                }
            })
            .collect();

        for col in dirty_cols {
            let stripes: Vec<u32> = self
                .zone_maps
                .get(&col)
                .map(|zm| {
                    zm.dirty_stripes
                        .keys()
                        .copied()
                        .filter(|&s| s >= min_stripe && s <= max_stripe)
                        .collect()
                })
                .unwrap_or_default();
            for s in stripes {
                self.column_stripe_stats(col, s);
            }
        }
    }

    #[inline]
    fn row_stripe_and_bit(row: u32) -> (u32, u8) {
        let r0 = row.saturating_sub(1);
        (r0 >> 6, (r0 & 63) as u8)
    }

    #[inline]
    pub fn hidden_stripe_masks(&self, stripe_id: u32) -> (u64, u64) {
        let flt = self
            .filter_hidden_stripes
            .get(&stripe_id)
            .copied()
            .unwrap_or(0);
        let man = self
            .manual_hidden_stripes
            .get(&stripe_id)
            .copied()
            .unwrap_or(0);
        (flt, man)
    }

    pub fn set_row_manual_hidden(&mut self, row: u32, hidden: bool) {
        if row == 0 {
            return;
        }
        let (stripe, bit) = Self::row_stripe_and_bit(row);
        let mask_bit = 1u64 << bit;
        if hidden {
            *self.manual_hidden_stripes.entry(stripe).or_insert(0) |= mask_bit;
            self.row_props.entry(row).or_default().hidden = true;
        } else {
            if let Some(m) = self.manual_hidden_stripes.get_mut(&stripe) {
                *m &= !mask_bit;
                if *m == 0 {
                    self.manual_hidden_stripes.remove(&stripe);
                }
            }
            let still_flt = self.is_row_filter_hidden_bit_only(row);
            if let Some(rp) = self.row_props.get_mut(&row) {
                rp.hidden = still_flt;
                if !rp.hidden && rp.height.is_none() {
                    self.row_props.remove(&row);
                }
            }
        }
    }

    pub fn set_row_filter_hidden(&mut self, row: u32, hidden: bool) {
        if row == 0 {
            return;
        }
        let (stripe, bit) = Self::row_stripe_and_bit(row);
        let mask_bit = 1u64 << bit;
        if hidden {
            *self.filter_hidden_stripes.entry(stripe).or_insert(0) |= mask_bit;
            self.row_props.entry(row).or_default().hidden = true;
        } else {
            if let Some(m) = self.filter_hidden_stripes.get_mut(&stripe) {
                *m &= !mask_bit;
                if *m == 0 {
                    self.filter_hidden_stripes.remove(&stripe);
                }
            }
            let still_man = self.is_row_manual_hidden(row);
            if let Some(rp) = self.row_props.get_mut(&row) {
                rp.hidden = still_man;
                if !rp.hidden && rp.height.is_none() {
                    self.row_props.remove(&row);
                }
            }
        }
    }

    pub fn clear_filter_hidden_rows(&mut self) {
        let stripes: Vec<(u32, u64)> = self
            .filter_hidden_stripes
            .iter()
            .map(|(&s, &m)| (s, m))
            .collect();
        self.filter_hidden_stripes.clear();
        for (stripe, mut mask) in stripes {
            while mask != 0 {
                let bit = mask.trailing_zeros();
                let row = (stripe << 6) + bit + 1;
                let still_man = self.is_row_manual_hidden(row);
                if let Some(rp) = self.row_props.get_mut(&row) {
                    rp.hidden = still_man;
                    if !rp.hidden && rp.height.is_none() {
                        self.row_props.remove(&row);
                    }
                }
                mask &= mask - 1;
            }
        }
    }

    pub fn sync_hidden_bitboards_from_row_props(&mut self) {
        self.manual_hidden_stripes.clear();
        self.filter_hidden_stripes.clear();
        for (&row, rp) in &self.row_props {
            if !rp.hidden || row == 0 {
                continue;
            }
            let (stripe, bit) = Self::row_stripe_and_bit(row);
            let mask_bit = 1u64 << bit;
            let in_filter = self
                .active_filter_rects
                .iter()
                .any(|r| row >= r.min_row && row <= r.max_row)
                || self
                    .auto_filter
                    .as_ref()
                    .map(|af| af.filter_mode && row > af.range.min_row && row <= af.range.max_row)
                    .unwrap_or(false);
            if in_filter {
                *self.filter_hidden_stripes.entry(stripe).or_insert(0) |= mask_bit;
            } else {
                *self.manual_hidden_stripes.entry(stripe).or_insert(0) |= mask_bit;
            }
        }
    }

    #[inline]
    fn is_row_filter_hidden_bit_only(&self, row: u32) -> bool {
        let (stripe, bit) = Self::row_stripe_and_bit(row);
        self.filter_hidden_stripes
            .get(&stripe)
            .map(|&m| ((m >> bit) & 1) != 0)
            .unwrap_or(false)
    }

    #[inline]
    pub fn is_row_manual_hidden(&self, row: u32) -> bool {
        let (stripe, bit) = Self::row_stripe_and_bit(row);
        self.manual_hidden_stripes
            .get(&stripe)
            .map(|&m| ((m >> bit) & 1) != 0)
            .unwrap_or(false)
    }

    #[inline]
    pub fn is_row_filter_hidden(&self, row: u32) -> bool {
        if !self.filter_hidden_stripes.is_empty() || !self.manual_hidden_stripes.is_empty() {
            return self.is_row_filter_hidden_bit_only(row);
        }
        if !self.is_row_hidden(row) {
            return false;
        }
        self.active_filter_rects
            .iter()
            .any(|r| row >= r.min_row && row <= r.max_row)
    }

    #[inline]
    pub fn is_row_hidden(&self, row: u32) -> bool {
        let (stripe, bit) = Self::row_stripe_and_bit(row);
        let bit_hid = ((self
            .filter_hidden_stripes
            .get(&stripe)
            .copied()
            .unwrap_or(0)
            | self
                .manual_hidden_stripes
                .get(&stripe)
                .copied()
                .unwrap_or(0))
            >> bit)
            & 1
            != 0;
        if bit_hid {
            return true;
        }
        self.row_props.get(&row).map(|p| p.hidden).unwrap_or(false)
    }

    /// Bitboard `#SPILL!` collision check: tests `(present_mask & !spill_ghost_mask & styled_value_mask)`
    /// across `[anchor.row .. anchor.row + rows - 1, anchor.col .. anchor.col + cols - 1]` excluding `anchor`.
    pub fn has_spill_blocker(&self, anchor: CellAddr, rows: u32, cols: u16) -> bool {
        if rows <= 1 && cols <= 1 {
            return false;
        }
        let end_r = anchor.row.saturating_add(rows - 1);
        let end_c = anchor.col.saturating_add(cols - 1);
        if end_r > EXCEL_MAX_ROWS || end_c > EXCEL_MAX_COLS {
            return true;
        }
        let lo_seg = (anchor.col - 1) >> 6;
        let hi_seg = (end_c - 1) >> 6;
        let (anchor_seg, anchor_bit) = Self::seg_and_bit(anchor.col);

        for (&r, segs) in self.rows.range(anchor.row..=end_r) {
            for (&seg_id, seg) in segs.range(lo_seg..=hi_seg) {
                let mut win = segment_window_mask(seg_id, anchor.col, end_c);
                if r == anchor.row && seg_id == anchor_seg {
                    win &= !(1u64 << anchor_bit);
                }
                let mut candidates = seg.present_mask & !seg.spill_ghost_mask & win;
                while candidates != 0 {
                    let bit = candidates.trailing_zeros() as u8;
                    candidates &= candidates - 1;
                    if let Some(c) = seg.get(bit) {
                        if c.raw_formula.is_some() || !c.value.is_blank() {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    pub fn iter_all_rows(&self) -> Vec<(u32, Vec<(u16, &StoredCell)>)> {
        let mut all_row_nums: std::collections::BTreeSet<u32> = self.rows.keys().copied().collect();
        for (&r, props) in &self.row_props {
            if props.height.is_some() || props.hidden {
                all_row_nums.insert(r);
            }
        }
        let mut result = Vec::with_capacity(all_row_nums.len());
        for r in all_row_nums {
            let mut cells = Vec::new();
            if let Some(segs) = self.rows.get(&r) {
                for (&seg_id, seg) in segs {
                    for (bit, cell) in seg.slots() {
                        cells.push(((seg_id << 6) + (*bit as u16) + 1, cell));
                    }
                }
            }
            result.push((r, cells));
        }
        result
    }
}

#[inline]
fn segment_window_mask(seg_id: u16, lo_c: u16, hi_c: u16) -> u64 {
    let seg_start_c = (seg_id << 6) + 1;
    let seg_end_c = seg_start_c + 63;
    let start_bit = lo_c.saturating_sub(seg_start_c).min(63) as u32;
    let end_bit = if hi_c >= seg_end_c {
        63
    } else {
        (hi_c - seg_start_c) as u32
    };
    let low_clear = !0u64 << start_bit;
    let high_clear = if end_bit == 63 {
        !0u64
    } else {
        (1u64 << (end_bit + 1)) - 1
    };
    low_clear & high_clear
}

/// ECMA-376 Structured Table specification (`xl/tables/tableN.xml`) bound to a worksheet rectangle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSpec {
    pub id: u32,
    pub name: String,
    pub display_name: String,
    pub sheet_id: SheetId,
    pub rect: CellRect,
    pub header_rows: u32,
    pub totals_rows: u32,
    pub columns: Vec<String>,
}

impl TableSpec {
    pub fn find_col_offset(&self, raw_col_name: &str) -> Option<u16> {
        let unescaped = unescape_table_token(raw_col_name);
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(&unescaped))
            .map(|idx| idx as u16)
    }

    /// Resolves an ECMA-376 structured reference inner specifier (the text inside `Table1[...]`)
    /// into a concrete `(SheetId, CellRect)` supporting `#All`, `#Data`, `#Headers`, `#Totals`,
    /// `#This Row` / `@`, single columns, `[Col1]:[Col2]` spans, and `'x` escape sequences.
    pub fn resolve_spec(
        &self,
        caller_sheet: SheetId,
        caller: CellAddr,
        inner_spec: &str,
    ) -> Result<(SheetId, CellRect), CalcError> {
        let trimmed = inner_spec.trim();
        if trimmed.is_empty() {
            return self.build_sub_rect(
                false,
                true,
                false,
                false,
                false,
                None,
                caller_sheet,
                caller,
            );
        }

        if let Some(at_col) = trimmed.strip_prefix('@') {
            let col_clean = strip_single_outer_brackets(at_col.trim());
            let col_span = if col_clean.is_empty() {
                None
            } else {
                Some(parse_col_span_tokens(col_clean)?)
            };
            return self.build_sub_rect(
                false,
                false,
                false,
                false,
                true,
                col_span,
                caller_sheet,
                caller,
            );
        }

        if !trimmed.starts_with('[') && !trimmed.starts_with('#') {
            return self.build_sub_rect(
                false,
                true,
                false,
                false,
                false,
                Some((inner_spec.to_owned(), inner_spec.to_owned())),
                caller_sheet,
                caller,
            );
        }

        let top_parts = split_top_level_commas(trimmed);
        let mut flag_all = false;
        let mut flag_data = false;
        let mut flag_headers = false;
        let mut flag_totals = false;
        let mut flag_this_row = false;
        let mut col_span: Option<(String, String)> = None;

        for part in top_parts {
            let p_trim = part.trim();
            if p_trim.is_empty() {
                return Err(CalcError::Value);
            }
            let unwrapped = strip_single_outer_brackets(p_trim);
            let uw_trim = unwrapped.trim();
            if uw_trim.eq_ignore_ascii_case("#All") {
                flag_all = true;
            } else if uw_trim.eq_ignore_ascii_case("#Data") {
                flag_data = true;
            } else if uw_trim.eq_ignore_ascii_case("#Headers") {
                flag_headers = true;
            } else if uw_trim.eq_ignore_ascii_case("#Totals") {
                flag_totals = true;
            } else if uw_trim.eq_ignore_ascii_case("#This Row") || uw_trim == "@" {
                flag_this_row = true;
            } else if let Some(after_at) = uw_trim.strip_prefix('@') {
                flag_this_row = true;
                let c_clean = strip_single_outer_brackets(after_at.trim());
                if !c_clean.is_empty() {
                    col_span = Some(parse_col_span_tokens(c_clean)?);
                }
            } else {
                col_span = Some(parse_col_span_tokens(p_trim)?);
            }
        }

        if !flag_all && !flag_data && !flag_headers && !flag_totals && !flag_this_row {
            flag_data = true;
        }

        self.build_sub_rect(
            flag_all,
            flag_data,
            flag_headers,
            flag_totals,
            flag_this_row,
            col_span,
            caller_sheet,
            caller,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_sub_rect(
        &self,
        flag_all: bool,
        flag_data: bool,
        flag_headers: bool,
        flag_totals: bool,
        flag_this_row: bool,
        col_span: Option<(String, String)>,
        caller_sheet: SheetId,
        caller: CellAddr,
    ) -> Result<(SheetId, CellRect), CalcError> {
        let (min_c, max_c) = match col_span {
            None => (self.rect.min_col, self.rect.max_col),
            Some((c1_name, c2_name)) => {
                let o1 = self.find_col_offset(&c1_name).ok_or(CalcError::Ref)?;
                let o2 = self.find_col_offset(&c2_name).ok_or(CalcError::Ref)?;
                let lo = o1.min(o2);
                let hi = o1.max(o2);
                (self.rect.min_col + lo, self.rect.min_col + hi)
            }
        };

        let data_start = self.rect.min_row + self.header_rows;
        let data_end = self.rect.max_row.saturating_sub(self.totals_rows);

        let (min_r, max_r) = if flag_this_row {
            if caller_sheet != self.sheet_id || caller.row < data_start || caller.row > data_end {
                return Err(CalcError::Value);
            }
            (caller.row, caller.row)
        } else if flag_all {
            (self.rect.min_row, self.rect.max_row)
        } else {
            let mut intervals: Vec<(u32, u32)> = Vec::new();
            if flag_headers && self.header_rows > 0 {
                intervals.push((self.rect.min_row, self.rect.min_row + self.header_rows - 1));
            }
            if flag_data && data_start <= data_end {
                intervals.push((data_start, data_end));
            }
            if flag_totals && self.totals_rows > 0 {
                intervals.push((self.rect.max_row - self.totals_rows + 1, self.rect.max_row));
            }
            if intervals.is_empty() {
                return Err(CalcError::Ref);
            }
            let lo = intervals.iter().fold(u32::MAX, |acc, x| acc.min(x.0));
            let hi = intervals.iter().fold(0u32, |acc, x| acc.max(x.1));
            (lo, hi)
        };

        let sub = CellRect::new(min_r, min_c, max_r, max_c).map_err(|_| CalcError::Ref)?;
        Ok((self.sheet_id, sub))
    }
}

fn unescape_table_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if let Some(escaped) = chars.next() {
                out.push(escaped);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_single_outer_brackets(s: &str) -> &str {
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'[' && bytes[bytes.len() - 1] == b']' {
        let mut depth = 0i32;
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'\'' {
                i += 2;
                continue;
            }
            if bytes[i] == b'[' {
                depth += 1;
            } else if bytes[i] == b']' {
                depth -= 1;
                if depth == 0 && i + 1 < bytes.len() {
                    return s;
                }
            }
            i += 1;
        }
        return &s[1..bytes.len() - 1];
    }
    s
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            i += 2;
            continue;
        }
        if bytes[i] == b'[' {
            depth += 1;
        } else if bytes[i] == b']' {
            depth -= 1;
        } else if bytes[i] == b',' && depth == 0 {
            parts.push(&s[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    parts.push(&s[start..]);
    parts
}

fn parse_col_span_tokens(s: &str) -> Result<(String, String), CalcError> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut colon_pos = None;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            i += 2;
            continue;
        }
        if bytes[i] == b'[' {
            depth += 1;
        } else if bytes[i] == b']' {
            depth -= 1;
        } else if bytes[i] == b':' && depth == 0 {
            colon_pos = Some(i);
            break;
        }
        i += 1;
    }
    match colon_pos {
        Some(pos) => {
            let lhs = strip_single_outer_brackets(s[..pos].trim());
            let rhs = strip_single_outer_brackets(s[pos + 1..].trim());
            Ok((lhs.to_owned(), rhs.to_owned()))
        }
        None => {
            let single = strip_single_outer_brackets(s);
            Ok((single.to_owned(), single.to_owned()))
        }
    }
}
