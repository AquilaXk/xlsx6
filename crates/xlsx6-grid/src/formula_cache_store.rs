//! Multi-epoch versioned cell evaluation cache (`EpochCacheStore`) with 64-bit monotonic
//! generation counters, O(1) dependency-group bitmask invalidation, `HierBitTree64`-backed
//! 2D dynamic-array spill-footprint conflict detection, 2D tiled Copy-on-Write range diff
//! snapshots, and memory-budgeted 2-bit aging CLOCK eviction.
//!
//! Pure-Rust, zero external dependencies, `#![forbid(unsafe_code)]`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::bit_tree::{HierBitTree64, SparseColBitMatrix};
use crate::bitgrid::CellValue;
use crate::coord::{CellAddr, CellRect, PackedCoord, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

// ---------------------------------------------------------------------------
// Monotonic Epochs, Dependency Group Masks & Volatility Classes
// ---------------------------------------------------------------------------

/// Strictly monotonic 64-bit evaluation generation counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Epoch(pub u64);

impl Epoch {
    pub const ZERO: Self = Self(0);

    #[inline]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    #[inline]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// 64-bit fast-path dependency group bitmask.
///
/// Each bit `0..64` represents a logical invalidation group (e.g. a workbook sheet partition,
/// a defined-name namespace, a table column group, or a volatile recalculation bucket).
/// Invalidating a group stamps `group_epochs[bit] = current_epoch` in O(1); cached entries
/// record their `computed_epoch` and `dep_mask`, allowing lazy O(popcnt) staleness validation
/// on lookup without eagerly scanning the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct DepGroupMask(pub u64);

impl DepGroupMask {
    pub const EMPTY: Self = Self(0);
    pub const ALL: Self = Self(u64::MAX);

    #[inline]
    pub const fn single(group_bit: u8) -> Self {
        if group_bit < 64 {
            Self(1u64 << group_bit)
        } else {
            Self(0)
        }
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    #[inline]
    pub const fn contains_bit(self, bit: u8) -> bool {
        bit < 64 && (self.0 & (1u64 << bit)) != 0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }
}

/// Formula volatility classification for fine-grained invalidation passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VolatileClass {
    /// Pure deterministic formula (only invalidated by explicit cell/group/sheet dependency).
    #[default]
    Pure,
    /// Recalculates on every volatile tick (`OFFSET`, `INDIRECT`, `INFO`, `CELL`).
    RecalcAlways,
    /// Time-dependent (`NOW`, `TODAY`) — invalidated when wall-clock tick advances.
    TimeDependent,
    /// Stochastic (`RAND`, `RANDBETWEEN`, `RANDARRAY`) — invalidated on RNG seed bump.
    RandomSeed,
    /// External link / RTD / Web data feed.
    ExternalLink,
}

impl VolatileClass {
    #[inline]
    const fn index(self) -> usize {
        match self {
            VolatileClass::Pure => 0,
            VolatileClass::RecalcAlways => 1,
            VolatileClass::TimeDependent => 2,
            VolatileClass::RandomSeed => 3,
            VolatileClass::ExternalLink => 4,
        }
    }
}

/// Complete dependency descriptor attached to a cached cell evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DependencyTag {
    /// Fast 64-bit group mask (`0..64`).
    pub mask: DepGroupMask,
    /// Optional extended dependency group IDs (`>= 64`) for ultra-large workbooks.
    pub overflow_groups: Vec<u32>,
    /// Volatility class of the formula.
    pub volatile: VolatileClass,
    /// Optional source formula AST fingerprint for cache-key verification.
    pub formula_fingerprint: u64,
}

impl DependencyTag {
    pub fn pure(mask: DepGroupMask) -> Self {
        Self {
            mask,
            overflow_groups: Vec::new(),
            volatile: VolatileClass::Pure,
            formula_fingerprint: 0,
        }
    }

    pub fn with_volatile(mut self, volatile: VolatileClass) -> Self {
        self.volatile = volatile;
        self
    }

    pub fn with_fingerprint(mut self, fp: u64) -> Self {
        self.formula_fingerprint = fp;
        self
    }

    pub fn add_group(&mut self, group_id: u32) {
        if group_id < 64 {
            self.mask = self.mask.union(DepGroupMask::single(group_id as u8));
        } else if !self.overflow_groups.contains(&group_id) {
            self.overflow_groups.push(group_id);
        }
    }
}

// ---------------------------------------------------------------------------
// Cached Evaluation Entry & Memory Accounting
// ---------------------------------------------------------------------------

/// Cached evaluation result stored inside `EpochCacheStore`.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedEvalEntry {
    pub value: CellValue,
    pub computed_epoch: Epoch,
    pub last_access_epoch: Epoch,
    pub dep_tag: DependencyTag,
    /// Optional active spill footprint owned by this formula cell.
    pub spill_rect: Option<CellRect>,
    /// Recorded evaluation duration in microseconds (used to bias CLOCK retention).
    pub eval_cost_us: u32,
    /// Pinned entries cannot be evicted by memory-budget pressure (still subject to explicit removal).
    pub pinned: bool,
    /// Estimated total heap + struct memory footprint in bytes.
    pub approx_bytes: usize,
}

impl CachedEvalEntry {
    /// Creates a new cached entry and computes its exact memory footprint estimate.
    pub fn new(
        value: CellValue,
        computed_epoch: Epoch,
        dep_tag: DependencyTag,
        spill_rect: Option<CellRect>,
        eval_cost_us: u32,
        pinned: bool,
    ) -> Self {
        let approx_bytes = estimate_entry_bytes(&value, &dep_tag);
        Self {
            value,
            computed_epoch,
            last_access_epoch: computed_epoch,
            dep_tag,
            spill_rect,
            eval_cost_us,
            pinned,
            approx_bytes,
        }
    }
}

/// Estimates total memory consumption of a `CellValue`.
#[inline]
pub fn estimate_cell_value_bytes(val: &CellValue) -> usize {
    let base = std::mem::size_of::<CellValue>();
    match val {
        CellValue::Text(s) => base + s.capacity().max(s.len()),
        _ => base,
    }
}

/// Estimates total memory consumption of a `CachedEvalEntry` including index overhead.
#[inline]
pub fn estimate_entry_bytes(val: &CellValue, dep_tag: &DependencyTag) -> usize {
    const INDEX_OVERHEAD: usize = 64;
    std::mem::size_of::<CachedEvalEntry>()
        + estimate_cell_value_bytes(val).saturating_sub(std::mem::size_of::<CellValue>())
        + dep_tag.overflow_groups.capacity() * std::mem::size_of::<u32>()
        + INDEX_OVERHEAD
}

// ---------------------------------------------------------------------------
// HierBitTree64-Backed 2D Spill-Footprint Conflict & Overlap Detector
// ---------------------------------------------------------------------------

/// Metadata for a registered dynamic-array spill region anchored at `anchor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpillFootprint {
    pub sheet: SheetId,
    pub anchor: CellAddr,
    pub rect: CellRect,
    pub epoch: Epoch,
    pub formula_fingerprint: u64,
}

/// Specific reason a candidate dynamic-array spill cannot materialize cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpillConflictKind {
    /// Candidate spill extends beyond Excel's `1_048_576 x 16_384` sheet boundaries.
    OutOfSheetBounds {
        requested_max_row: u64,
        requested_max_col: u32,
    },
    /// Blocked by one or more non-empty static/formula cells (excluding the anchor itself).
    StaticCellsBlocking(Vec<CellAddr>),
    /// Overlaps another active dynamic-array spill region.
    OverlapsSpill {
        other_anchor: CellAddr,
        other_rect: CellRect,
        overlap: CellRect,
    },
}

/// Detailed conflict inspection report returned by `SpillFootprintIndex::detect_conflicts`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpillConflictReport {
    pub conflicts: Vec<SpillConflictKind>,
}

impl SpillConflictReport {
    #[inline]
    pub fn is_clear(&self) -> bool {
        self.conflicts.is_empty()
    }

    #[inline]
    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }

    /// Returns total number of blocking static cells reported.
    pub fn static_blocker_count(&self) -> usize {
        self.conflicts
            .iter()
            .map(|c| match c {
                SpillConflictKind::StaticCellsBlocking(v) => v.len(),
                _ => 0,
            })
            .sum()
    }

    /// Returns all overlapping spill anchor cells.
    pub fn overlapping_anchors(&self) -> Vec<CellAddr> {
        self.conflicts
            .iter()
            .filter_map(|c| match c {
                SpillConflictKind::OverlapsSpill { other_anchor, .. } => Some(*other_anchor),
                _ => None,
            })
            .collect()
    }
}

/// Per-sheet `HierBitTree64` bitboard matrices tracking both static occupied cells and active
/// dynamic-array spill footprints.
#[derive(Debug, Clone, Default)]
struct SheetSpillState {
    /// Occupied static/formula cells (non-spill-ghost cells that block incoming spills).
    occupied_static: SparseColBitMatrix,
    /// Union of all active spill body cells (excluding anchors, or including full rect minus anchor).
    /// We store the FULL spill rect (including anchor) in `spill_body_bits` for fast intersection
    /// queries, and resolve exact ownership via `active_spills` + `col_to_anchors`.
    spill_body_bits: SparseColBitMatrix,
    /// Active spills keyed by anchor coordinate.
    active_spills: BTreeMap<CellAddr, SpillFootprint>,
    /// Secondary column index mapping `col -> set of anchors whose spill spans `col``
    /// for O(overlapping_spills_in_cols) ownership resolution without scanning unrelated columns.
    col_anchors: BTreeMap<u16, Vec<CellAddr>>,
}

impl SheetSpillState {
    fn set_rect_bits(matrix: &mut SparseColBitMatrix, rect: CellRect, value: bool) {
        for col in rect.min_col..=rect.max_col {
            if value {
                let mut r = rect.min_row;
                while r <= rect.max_row {
                    // Fast 64-row leaf word fill when spanning full 64-row stripes
                    let r0 = r - 1;
                    let bit = r0 & 63;
                    let leaf_end = (r0 | 63) + 1;
                    if bit == 0 && leaf_end <= rect.max_row {
                        // Insert via leaf word mask when column tree exists; otherwise fall back
                        // cleanly to word-level setting via insert loop only for partial edges
                        let mut end_r = leaf_end;
                        while end_r <= rect.max_row {
                            for rr in r..=end_r {
                                matrix.insert(rr, col);
                            }
                            r = end_r + 1;
                            if r > rect.max_row {
                                break;
                            }
                            end_r = (((r - 1) | 63) + 1).min(rect.max_row);
                        }
                        break;
                    } else {
                        matrix.insert(r, col);
                        r += 1;
                    }
                }
            } else {
                for r in rect.min_row..=rect.max_row {
                    matrix.remove(r, col);
                }
            }
        }
    }

    /// Sets or clears a contiguous `[min_row..=max_row]` span inside a `HierBitTree64` using
    /// full 64-bit word operations (`set_leaf_word`) — O((max_row - min_row) / 64) instead of O(height)!
    fn set_row_span_word_fast(tree: &mut HierBitTree64, min_row: u32, max_row: u32, set: bool) {
        if min_row == 0 || min_row > max_row || min_row > EXCEL_MAX_ROWS {
            return;
        }
        let lo = min_row;
        let hi = max_row.min(EXCEL_MAX_ROWS);
        let lo_leaf = ((lo - 1) >> 6) as u16;
        let hi_leaf = ((hi - 1) >> 6) as u16;
        let lo_bit = ((lo - 1) & 63) as u8;
        let hi_bit = ((hi - 1) & 63) as u8;

        for leaf_idx in lo_leaf..=hi_leaf {
            let mut mask = u64::MAX;
            if leaf_idx == lo_leaf {
                mask &= !0u64 << lo_bit;
            }
            if leaf_idx == hi_leaf && hi_bit < 63 {
                mask &= (1u64 << (hi_bit + 1)) - 1;
            }
            let cur = tree.leaf_word(leaf_idx);
            let next = if set { cur | mask } else { cur & !mask };
            tree.set_leaf_word(leaf_idx, next);
        }
    }

    fn rebuild_col_spill_bits(&mut self, col: u16) {
        // Recompute the exact union bitset for `col` from active spills touching `col`.
        let mut rebuilt = HierBitTree64::new();
        if let Some(anchors) = self.col_anchors.get(&col) {
            for anchor in anchors {
                if let Some(fp) = self.active_spills.get(anchor) {
                    Self::set_row_span_word_fast(
                        &mut rebuilt,
                        fp.rect.min_row,
                        fp.rect.max_row,
                        true,
                    );
                }
            }
        }
        // Clear old column bits in spill_body_bits and copy rebuilt leaves
        if let Some(existing) = self.spill_body_bits.column_tree(col) {
            let rows_to_clear: Vec<u32> = existing.iter_range(1, EXCEL_MAX_ROWS).collect();
            for r in rows_to_clear {
                self.spill_body_bits.remove(r, col);
            }
        }
        for r in rebuilt.iter_range(1, EXCEL_MAX_ROWS) {
            self.spill_body_bits.insert(r, col);
        }
    }

    fn add_anchor_to_cols(&mut self, anchor: CellAddr, rect: CellRect) {
        for col in rect.min_col..=rect.max_col {
            let list = self.col_anchors.entry(col).or_default();
            if !list.contains(&anchor) {
                list.push(anchor);
            }
        }
    }

    fn remove_anchor_from_cols(&mut self, anchor: CellAddr, rect: CellRect) {
        for col in rect.min_col..=rect.max_col {
            let mut empty = false;
            if let Some(list) = self.col_anchors.get_mut(&col) {
                list.retain(|&a| a != anchor);
                empty = list.is_empty();
            }
            if empty {
                self.col_anchors.remove(&col);
            }
        }
    }
}

/// Multi-sheet 2D dynamic-array spill conflict & overlap engine backed by `HierBitTree64`.
#[derive(Debug, Clone, Default)]
pub struct SpillFootprintIndex {
    sheets: BTreeMap<SheetId, SheetSpillState>,
    total_conflicts_detected: u64,
}

impl SpillFootprintIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks a static/formula cell as occupied (non-blank) or vacant for spill-blocking checks.
    pub fn set_static_occupied(&mut self, sheet: SheetId, addr: CellAddr, occupied: bool) {
        let st = self.sheets.entry(sheet).or_default();
        if occupied {
            st.occupied_static.insert(addr.row, addr.col);
        } else {
            st.occupied_static.remove(addr.row, addr.col);
        }
    }

    /// Bulk-marks a rectangle of static occupied cells.
    pub fn set_static_rect_occupied(&mut self, sheet: SheetId, rect: CellRect, occupied: bool) {
        let st = self.sheets.entry(sheet).or_default();
        SheetSpillState::set_rect_bits(&mut st.occupied_static, rect, occupied);
    }

    /// Tests whether a static cell is marked occupied.
    #[inline]
    pub fn is_static_occupied(&self, sheet: SheetId, addr: CellAddr) -> bool {
        self.sheets
            .get(&sheet)
            .map(|st| st.occupied_static.contains(addr.row, addr.col))
            .unwrap_or(false)
    }

    /// Detects whether spilling a `height x width` dynamic array anchored at `anchor` would
    /// overflow Excel sheet bounds, collide with occupied static cells, or overlap any other
    /// active dynamic-array spill region.
    ///
    /// Uses `HierBitTree64::count_in_range` + `HierBitTree64::iter_range` so sparse 1M-row sheets
    /// skip all empty gaps in O(1) via hardware TZCNT/POPCNT.
    pub fn detect_conflicts(
        &mut self,
        sheet: SheetId,
        anchor: CellAddr,
        height: u32,
        width: u16,
        max_reported_blockers: usize,
    ) -> SpillConflictReport {
        let mut report = SpillConflictReport::default();
        let eff_h = height.max(1);
        let eff_w = width.max(1);

        let end_row_u64 = (anchor.row as u64) + (eff_h as u64) - 1;
        let end_col_u32 = (anchor.col as u32) + (eff_w as u32) - 1;
        if end_row_u64 > EXCEL_MAX_ROWS as u64 || end_col_u32 > EXCEL_MAX_COLS as u32 {
            report.conflicts.push(SpillConflictKind::OutOfSheetBounds {
                requested_max_row: end_row_u64,
                requested_max_col: end_col_u32,
            });
            self.total_conflicts_detected += 1;
            return report;
        }

        let candidate = CellRect {
            min_row: anchor.row,
            min_col: anchor.col,
            max_row: end_row_u64 as u32,
            max_col: end_col_u32 as u16,
        };

        let Some(st) = self.sheets.get(&sheet) else {
            return report;
        };

        // 1. Check static blocking cells via HierBitTree64 POPCNT + TZCNT range iteration
        let cap = max_reported_blockers.max(1);
        let mut blockers = Vec::new();
        for col in candidate.min_col..=candidate.max_col {
            if blockers.len() >= cap {
                break;
            }
            if let Some(col_tree) = st.occupied_static.column_tree(col) {
                if col_tree.count_in_range(candidate.min_row, candidate.max_row) == 0 {
                    continue;
                }
                for row in col_tree.iter_range(candidate.min_row, candidate.max_row) {
                    let cell = CellAddr { row, col };
                    if cell == anchor {
                        continue; // Anchor cell holds the spilling formula itself
                    }
                    blockers.push(cell);
                    if blockers.len() >= cap {
                        break;
                    }
                }
            }
        }
        if !blockers.is_empty() {
            report
                .conflicts
                .push(SpillConflictKind::StaticCellsBlocking(blockers));
        }

        // 2. Check overlapping active spills via HierBitTree64 fast bitboard probe first
        let mut maybe_overlapping_cols = false;
        for col in candidate.min_col..=candidate.max_col {
            if let Some(col_tree) = st.spill_body_bits.column_tree(col) {
                if col_tree.count_in_range(candidate.min_row, candidate.max_row) > 0 {
                    maybe_overlapping_cols = true;
                    break;
                }
            }
        }
        if maybe_overlapping_cols {
            let mut seen_anchors = HashSet::new();
            for col in candidate.min_col..=candidate.max_col {
                if let Some(anchors) = st.col_anchors.get(&col) {
                    for &other_anchor in anchors {
                        if other_anchor == anchor || !seen_anchors.insert(other_anchor) {
                            continue;
                        }
                        if let Some(other_fp) = st.active_spills.get(&other_anchor) {
                            if let Some(overlap) = rect_intersection(candidate, other_fp.rect) {
                                report.conflicts.push(SpillConflictKind::OverlapsSpill {
                                    other_anchor,
                                    other_rect: other_fp.rect,
                                    overlap,
                                });
                            }
                        }
                    }
                }
            }
        }

        if report.has_conflicts() {
            self.total_conflicts_detected += 1;
        }
        report
    }

    /// Registers or resizes an active spill footprint after conflict verification.
    ///
    /// If `anchor` already has an active spill, performs an incremental resize updating only
    /// affected columns cleanly. Returns `Err(SpillConflictReport)` without mutating state if
    /// any conflict exists.
    pub fn register_or_resize_spill(
        &mut self,
        sheet: SheetId,
        anchor: CellAddr,
        height: u32,
        width: u16,
        epoch: Epoch,
        formula_fingerprint: u64,
    ) -> Result<SpillFootprint, SpillConflictReport> {
        let report = self.detect_conflicts(sheet, anchor, height, width, 16);
        if report.has_conflicts() {
            return Err(report);
        }
        let rect = CellRect {
            min_row: anchor.row,
            min_col: anchor.col,
            max_row: anchor.row + height.max(1) - 1,
            max_col: anchor.col + width.max(1) - 1,
        };
        let fp = SpillFootprint {
            sheet,
            anchor,
            rect,
            epoch,
            formula_fingerprint,
        };

        let st = self.sheets.entry(sheet).or_default();
        let old_rect = st.active_spills.insert(anchor, fp).map(|old| old.rect);
        if let Some(prev) = old_rect {
            if prev == rect {
                return Ok(fp);
            }
            // Remove anchor from columns no longer covered, add to new columns, update bitboards
            st.remove_anchor_from_cols(anchor, prev);
            st.add_anchor_to_cols(anchor, rect);

            let min_c = prev.min_col.min(rect.min_col);
            let max_c = prev.max_col.max(rect.max_col);
            for col in min_c..=max_c {
                st.rebuild_col_spill_bits(col);
            }
        } else {
            st.add_anchor_to_cols(anchor, rect);
            SheetSpillState::set_rect_bits(&mut st.spill_body_bits, rect, true);
        }
        Ok(fp)
    }

    /// Unregisters an active spill anchored at `(sheet, anchor)`, freeing its 2D bitboard region.
    pub fn unregister_spill(&mut self, sheet: SheetId, anchor: CellAddr) -> Option<SpillFootprint> {
        let st = self.sheets.get_mut(&sheet)?;
        let removed = st.active_spills.remove(&anchor)?;
        st.remove_anchor_from_cols(anchor, removed.rect);
        for col in removed.rect.min_col..=removed.rect.max_col {
            st.rebuild_col_spill_bits(col);
        }
        Some(removed)
    }

    /// Returns the spill footprint owning cell `(sheet, addr)` (either as anchor or ghost cell).
    pub fn owner_of_cell(&self, sheet: SheetId, addr: CellAddr) -> Option<SpillFootprint> {
        let st = self.sheets.get(&sheet)?;
        if !st.spill_body_bits.contains(addr.row, addr.col) {
            return None;
        }
        let anchors = st.col_anchors.get(&addr.col)?;
        for &anchor in anchors {
            if let Some(fp) = st.active_spills.get(&anchor) {
                if fp.rect.contains(addr) {
                    return Some(*fp);
                }
            }
        }
        None
    }

    /// Finds all active spill footprints on `sheet` intersecting `rect` (for edit invalidation).
    pub fn query_spills_intersecting(&self, sheet: SheetId, rect: CellRect) -> Vec<SpillFootprint> {
        let Some(st) = self.sheets.get(&sheet) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for col in rect.min_col..=rect.max_col {
            if let Some(col_tree) = st.spill_body_bits.column_tree(col) {
                if col_tree.count_in_range(rect.min_row, rect.max_row) == 0 {
                    continue;
                }
            } else {
                continue;
            }
            if let Some(anchors) = st.col_anchors.get(&col) {
                for &anchor in anchors {
                    if !seen.insert(anchor) {
                        continue;
                    }
                    if let Some(fp) = st.active_spills.get(&anchor) {
                        if fp.rect.intersects(rect) {
                            out.push(*fp);
                        }
                    }
                }
            }
        }
        out
    }

    /// Returns the active spill footprint for a specific anchor, if any.
    pub fn get_spill(&self, sheet: SheetId, anchor: CellAddr) -> Option<SpillFootprint> {
        self.sheets
            .get(&sheet)
            .and_then(|st| st.active_spills.get(&anchor).copied())
    }

    /// Returns total number of active spill regions across all sheets.
    pub fn active_spill_count(&self) -> usize {
        self.sheets.values().map(|s| s.active_spills.len()).sum()
    }

    /// Returns cumulative number of conflict detections recorded.
    #[inline]
    pub fn total_conflicts_detected(&self) -> u64 {
        self.total_conflicts_detected
    }

    /// Clears all state for a single sheet.
    pub fn clear_sheet(&mut self, sheet: SheetId) {
        self.sheets.remove(&sheet);
    }
}

#[inline]
fn rect_intersection(a: CellRect, b: CellRect) -> Option<CellRect> {
    let min_row = a.min_row.max(b.min_row);
    let max_row = a.max_row.min(b.max_row);
    let min_col = a.min_col.max(b.min_col);
    let max_col = a.max_col.min(b.max_col);
    if min_row <= max_row && min_col <= max_col {
        Some(CellRect {
            min_row,
            min_col,
            max_row,
            max_col,
        })
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 2D Tiled Copy-on-Write Range Diff Snapshots
// ---------------------------------------------------------------------------

/// Tile dimensions: 64 rows x 16 columns (1,024 cells per tile).
///
/// Tiling keeps CoW structural sharing compact: a 1-cell edit on a 500,000-cell workbook
/// copies only a single tile via `Arc::make_mut`, and diffing two snapshots skips unchanged
/// tiles in O(1) via `Arc::ptr_eq`.
const COW_TILE_ROWS: u32 = 64;
const COW_TILE_COLS: u16 = 16;

/// Unique identifier for a captured Copy-on-Write snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotId(pub u64);

/// Coordinates of a 64x16 CoW tile on a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct TileKey {
    sheet: SheetId,
    tile_row: u32,
    tile_col: u16,
}

impl TileKey {
    #[inline]
    fn from_coord(sheet: SheetId, addr: CellAddr) -> Self {
        Self {
            sheet,
            tile_row: (addr.row - 1) / COW_TILE_ROWS,
            tile_col: (addr.col - 1) / COW_TILE_COLS,
        }
    }

    #[inline]
    fn bounding_rect(self) -> CellRect {
        let min_row = self.tile_row * COW_TILE_ROWS + 1;
        let max_row = (min_row + COW_TILE_ROWS - 1).min(EXCEL_MAX_ROWS);
        let min_col = self.tile_col * COW_TILE_COLS + 1;
        let max_col = (min_col + COW_TILE_COLS - 1).min(EXCEL_MAX_COLS);
        CellRect {
            min_row,
            min_col,
            max_row,
            max_col,
        }
    }
}

/// Compact local offset inside a 64x16 tile (`(local_row << 4) | local_col`, fits in `u16`).
#[inline]
fn local_tile_offset(addr: CellAddr) -> u16 {
    let lr = ((addr.row - 1) % COW_TILE_ROWS) as u16;
    let lc = (addr.col - 1) % COW_TILE_COLS;
    (lr << 4) | lc
}

#[inline]
fn addr_from_tile_offset(tile: TileKey, offset: u16) -> CellAddr {
    let lr = (offset >> 4) as u32;
    let lc = offset & 0x0F;
    CellAddr {
        row: tile.tile_row * COW_TILE_ROWS + lr + 1,
        col: tile.tile_col * COW_TILE_COLS + lc + 1,
    }
}

/// Immutable-when-shared 64x16 tile storing cached cell entries.
#[derive(Debug, Clone, Default)]
struct CowCacheTile {
    cells: BTreeMap<u16, CachedEvalEntry>,
}

/// Copy-on-Write tiled layer backing `EpochCacheStore` and all captured snapshots.
#[derive(Debug, Clone, Default)]
struct CowTileLayer {
    tiles: BTreeMap<TileKey, Arc<CowCacheTile>>,
}

impl CowTileLayer {
    fn get(&self, sheet: SheetId, addr: CellAddr) -> Option<&CachedEvalEntry> {
        let key = TileKey::from_coord(sheet, addr);
        let offset = local_tile_offset(addr);
        self.tiles.get(&key).and_then(|t| t.cells.get(&offset))
    }

    /// Inserts or updates a cell using Copy-on-Write (`Arc::make_mut`).
    /// Returns `(previous_entry, did_clone_shared_tile)`.
    fn insert(
        &mut self,
        sheet: SheetId,
        addr: CellAddr,
        entry: CachedEvalEntry,
    ) -> (Option<CachedEvalEntry>, bool) {
        let key = TileKey::from_coord(sheet, addr);
        let offset = local_tile_offset(addr);
        let tile_arc = self.tiles.entry(key).or_default();
        let was_shared = Arc::strong_count(tile_arc) > 1;
        let tile_mut = Arc::make_mut(tile_arc);
        let prev = tile_mut.cells.insert(offset, entry);
        (prev, was_shared)
    }

    /// Mutates an existing entry in place via CoW if present.
    fn get_mut(&mut self, sheet: SheetId, addr: CellAddr) -> (Option<&mut CachedEvalEntry>, bool) {
        let key = TileKey::from_coord(sheet, addr);
        let offset = local_tile_offset(addr);
        let Some(tile_arc) = self.tiles.get_mut(&key) else {
            return (None, false);
        };
        if !tile_arc.cells.contains_key(&offset) {
            return (None, false);
        }
        let was_shared = Arc::strong_count(tile_arc) > 1;
        let tile_mut = Arc::make_mut(tile_arc);
        (tile_mut.cells.get_mut(&offset), was_shared)
    }

    /// Removes a cell via CoW and prunes empty tiles.
    fn remove(&mut self, sheet: SheetId, addr: CellAddr) -> (Option<CachedEvalEntry>, bool) {
        let key = TileKey::from_coord(sheet, addr);
        let offset = local_tile_offset(addr);
        let Some(tile_arc) = self.tiles.get_mut(&key) else {
            return (None, false);
        };
        if !tile_arc.cells.contains_key(&offset) {
            return (None, false);
        }
        let was_shared = Arc::strong_count(tile_arc) > 1;
        let tile_mut = Arc::make_mut(tile_arc);
        let removed = tile_mut.cells.remove(&offset);
        let is_empty = tile_mut.cells.is_empty();
        if is_empty {
            self.tiles.remove(&key);
        }
        (removed, was_shared)
    }

    /// Returns number of active CoW tiles.
    #[inline]
    fn tile_count(&self) -> usize {
        self.tiles.len()
    }
}

/// Captured immutable Copy-on-Write snapshot of the cache state at a specific `Epoch`.
#[derive(Debug, Clone)]
pub struct CowRangeSnapshot {
    pub id: SnapshotId,
    pub epoch: Epoch,
    pub label: String,
    layer: CowTileLayer,
    pub entry_count: usize,
    pub total_bytes: usize,
}

impl CowRangeSnapshot {
    /// Looks up a cell's cached value as of this snapshot.
    pub fn get(&self, sheet: SheetId, addr: CellAddr) -> Option<&CachedEvalEntry> {
        self.layer.get(sheet, addr)
    }

    /// Number of tiles referenced by this snapshot (shared via `Arc`).
    #[inline]
    pub fn tile_count(&self) -> usize {
        self.layer.tile_count()
    }
}

/// Single cell difference between two snapshots or cache states.
#[derive(Debug, Clone, PartialEq)]
pub struct CellCacheDelta {
    pub sheet: SheetId,
    pub addr: CellAddr,
    pub before: Option<CellValue>,
    pub after: Option<CellValue>,
    pub before_epoch: Option<Epoch>,
    pub after_epoch: Option<Epoch>,
}

/// Summary report produced by diffing two Copy-on-Write snapshots.
#[derive(Debug, Clone, Default)]
pub struct RangeDiffReport {
    pub deltas: Vec<CellCacheDelta>,
    /// Number of tiles skipped in O(1) via `Arc::ptr_eq` pointer equality!
    pub tiles_skipped_shared: usize,
    /// Number of tiles actually inspected cell-by-cell.
    pub tiles_inspected: usize,
    pub added_count: usize,
    pub modified_count: usize,
    pub removed_count: usize,
    /// Tightest bounding rectangle of all changed cells per sheet.
    pub changed_bounds_by_sheet: BTreeMap<SheetId, CellRect>,
    /// Per-column change histogram keyed by `(sheet, col)`.
    pub changes_per_column: BTreeMap<(SheetId, u16), usize>,
}

impl RangeDiffReport {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.deltas.is_empty()
    }

    #[inline]
    pub fn total_changes(&self) -> usize {
        self.deltas.len()
    }

    fn record_delta(&mut self, delta: CellCacheDelta) {
        match (&delta.before, &delta.after) {
            (None, Some(_)) => self.added_count += 1,
            (Some(_), Some(_)) => self.modified_count += 1,
            (Some(_), None) => self.removed_count += 1,
            (None, None) => return,
        }
        let sheet = delta.sheet;
        let addr = delta.addr;
        self.changed_bounds_by_sheet
            .entry(sheet)
            .and_modify(|r| {
                r.min_row = r.min_row.min(addr.row);
                r.max_row = r.max_row.max(addr.row);
                r.min_col = r.min_col.min(addr.col);
                r.max_col = r.max_col.max(addr.col);
            })
            .or_insert_with(|| CellRect::single(addr));
        *self
            .changes_per_column
            .entry((sheet, addr.col))
            .or_insert(0) += 1;
        self.deltas.push(delta);
    }
}

/// Computes an exact cell-level diff between two `CowTileLayer`s, optionally scoped to
/// `(filter_sheet, filter_rect)`, skipping identical `Arc::ptr_eq` tiles in O(1).
fn diff_tile_layers(
    base: &CowTileLayer,
    target: &CowTileLayer,
    filter: Option<(SheetId, CellRect)>,
) -> RangeDiffReport {
    let mut report = RangeDiffReport::default();

    let mut base_iter = base.tiles.iter().peekable();
    let mut tgt_iter = target.tiles.iter().peekable();

    let tile_matches_filter = |tk: TileKey| -> bool {
        match filter {
            None => true,
            Some((s, rect)) => tk.sheet == s && tk.bounding_rect().intersects(rect),
        }
    };
    let addr_matches_filter = |sheet: SheetId, addr: CellAddr| -> bool {
        match filter {
            None => true,
            Some((s, rect)) => sheet == s && rect.contains(addr),
        }
    };

    while base_iter.peek().is_some() || tgt_iter.peek().is_some() {
        let ord = match (base_iter.peek(), tgt_iter.peek()) {
            (Some((bk, _)), Some((tk, _))) => bk.cmp(tk),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => break,
        };

        match ord {
            std::cmp::Ordering::Equal => {
                if let (Some((&tkey, base_tile)), Some((_, tgt_tile))) =
                    (base_iter.next(), tgt_iter.next())
                {
                    if !tile_matches_filter(tkey) {
                        continue;
                    }
                    // O(1) structural-sharing fast-skip!
                    if Arc::ptr_eq(base_tile, tgt_tile) {
                        report.tiles_skipped_shared += 1;
                        continue;
                    }
                    report.tiles_inspected += 1;
                    diff_two_tiles(tkey, base_tile, tgt_tile, &addr_matches_filter, &mut report);
                }
            }
            std::cmp::Ordering::Less => {
                if let Some((&tkey, base_tile)) = base_iter.next() {
                    if !tile_matches_filter(tkey) {
                        continue;
                    }
                    report.tiles_inspected += 1;
                    for (&off, entry) in &base_tile.cells {
                        let addr = addr_from_tile_offset(tkey, off);
                        if addr_matches_filter(tkey.sheet, addr) {
                            report.record_delta(CellCacheDelta {
                                sheet: tkey.sheet,
                                addr,
                                before: Some(entry.value.clone()),
                                after: None,
                                before_epoch: Some(entry.computed_epoch),
                                after_epoch: None,
                            });
                        }
                    }
                }
            }
            std::cmp::Ordering::Greater => {
                if let Some((&tkey, tgt_tile)) = tgt_iter.next() {
                    if !tile_matches_filter(tkey) {
                        continue;
                    }
                    report.tiles_inspected += 1;
                    for (&off, entry) in &tgt_tile.cells {
                        let addr = addr_from_tile_offset(tkey, off);
                        if addr_matches_filter(tkey.sheet, addr) {
                            report.record_delta(CellCacheDelta {
                                sheet: tkey.sheet,
                                addr,
                                before: None,
                                after: Some(entry.value.clone()),
                                before_epoch: None,
                                after_epoch: Some(entry.computed_epoch),
                            });
                        }
                    }
                }
            }
        }
    }

    report
}

fn diff_two_tiles<F>(
    tkey: TileKey,
    base: &CowCacheTile,
    target: &CowCacheTile,
    addr_filter: &F,
    report: &mut RangeDiffReport,
) where
    F: Fn(SheetId, CellAddr) -> bool,
{
    let mut bi = base.cells.iter().peekable();
    let mut ti = target.cells.iter().peekable();
    while bi.peek().is_some() || ti.peek().is_some() {
        let ord = match (bi.peek(), ti.peek()) {
            (Some((bo, _)), Some((to, _))) => bo.cmp(to),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => break,
        };
        match ord {
            std::cmp::Ordering::Equal => {
                if let (Some((&off, be)), Some((_, te))) = (bi.next(), ti.next()) {
                    let addr = addr_from_tile_offset(tkey, off);
                    if !addr_filter(tkey.sheet, addr) {
                        continue;
                    }
                    if !cell_values_bitwise_eq(&be.value, &te.value) {
                        report.record_delta(CellCacheDelta {
                            sheet: tkey.sheet,
                            addr,
                            before: Some(be.value.clone()),
                            after: Some(te.value.clone()),
                            before_epoch: Some(be.computed_epoch),
                            after_epoch: Some(te.computed_epoch),
                        });
                    }
                }
            }
            std::cmp::Ordering::Less => {
                if let Some((&off, be)) = bi.next() {
                    let addr = addr_from_tile_offset(tkey, off);
                    if addr_filter(tkey.sheet, addr) {
                        report.record_delta(CellCacheDelta {
                            sheet: tkey.sheet,
                            addr,
                            before: Some(be.value.clone()),
                            after: None,
                            before_epoch: Some(be.computed_epoch),
                            after_epoch: None,
                        });
                    }
                }
            }
            std::cmp::Ordering::Greater => {
                if let Some((&off, te)) = ti.next() {
                    let addr = addr_from_tile_offset(tkey, off);
                    if addr_filter(tkey.sheet, addr) {
                        report.record_delta(CellCacheDelta {
                            sheet: tkey.sheet,
                            addr,
                            before: None,
                            after: Some(te.value.clone()),
                            before_epoch: None,
                            after_epoch: Some(te.computed_epoch),
                        });
                    }
                }
            }
        }
    }
}

#[inline]
fn cell_values_bitwise_eq(a: &CellValue, b: &CellValue) -> bool {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => x.to_bits() == y.to_bits(),
        _ => a == b,
    }
}

// ---------------------------------------------------------------------------
// Memory-Budgeted 2-Bit Aging CLOCK Evictor
// ---------------------------------------------------------------------------

/// Memory and entry budget configuration for `EpochCacheStore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheMemoryBudget {
    /// Hard upper bound on estimated cache bytes before eviction triggers.
    pub max_bytes: usize,
    /// Target byte threshold to evict down to once `max_bytes` is breached (hysteresis).
    pub low_watermark_bytes: usize,
    /// Hard upper bound on number of cached cell entries.
    pub max_entries: usize,
    /// Formulas whose `eval_cost_us >= cost_protect_threshold_us` start with ref-count 3
    /// (surviving 3 clock sweeps) instead of 1, avoiding costly thrashing.
    pub cost_protect_threshold_us: u32,
}

impl Default for CacheMemoryBudget {
    fn default() -> Self {
        Self {
            max_bytes: 64 * 1024 * 1024,           // 64 MiB
            low_watermark_bytes: 48 * 1024 * 1024, // 48 MiB
            max_entries: 1_000_000,
            cost_protect_threshold_us: 500,
        }
    }
}

impl CacheMemoryBudget {
    /// Creates a tight budget with automatic 75% low watermark.
    pub const fn with_limits(max_bytes: usize, max_entries: usize) -> Self {
        let low = (max_bytes / 4) * 3;
        Self {
            max_bytes,
            low_watermark_bytes: low,
            max_entries,
            cost_protect_threshold_us: 500,
        }
    }
}

/// Slot in the 2-bit aging CLOCK ring buffer.
#[derive(Debug, Clone, Copy)]
struct ClockSlot {
    coord: PackedCoord,
    /// 2-bit aging counter (`0..=3`): incremented on hit, decremented on clock sweep, evicted at 0.
    ref_bits: u8,
    pinned: bool,
}

/// O(1) amortized 2-bit aging CLOCK-Pro ring with swap-remove compaction.
#[derive(Debug, Clone, Default)]
struct ClockRing {
    slots: Vec<ClockSlot>,
    index: HashMap<PackedCoord, usize>,
    hand: usize,
}

impl ClockRing {
    fn touch(&mut self, coord: PackedCoord, initial_ref: u8, pinned: bool) {
        if let Some(&pos) = self.index.get(&coord) {
            if let Some(slot) = self.slots.get_mut(pos) {
                slot.ref_bits = slot.ref_bits.saturating_add(1).min(3);
                slot.pinned = pinned;
            }
        } else {
            let pos = self.slots.len();
            self.slots.push(ClockSlot {
                coord,
                ref_bits: initial_ref.min(3),
                pinned,
            });
            self.index.insert(coord, pos);
        }
    }

    fn mark_hit(&mut self, coord: PackedCoord) {
        if let Some(&pos) = self.index.get(&coord) {
            if let Some(slot) = self.slots.get_mut(pos) {
                slot.ref_bits = slot.ref_bits.saturating_add(1).min(3);
            }
        }
    }

    fn remove(&mut self, coord: PackedCoord) -> bool {
        let Some(pos) = self.index.remove(&coord) else {
            return false;
        };
        let last_idx = self.slots.len().saturating_sub(1);
        self.slots.swap_remove(pos);
        if pos < last_idx {
            let moved_coord = self.slots[pos].coord;
            self.index.insert(moved_coord, pos);
        }
        if self.slots.is_empty() {
            self.hand = 0;
        } else if self.hand >= self.slots.len() {
            self.hand %= self.slots.len();
        }
        true
    }

    fn clear(&mut self) {
        self.slots.clear();
        self.index.clear();
        self.hand = 0;
    }

    #[inline]
    fn len(&self) -> usize {
        self.slots.len()
    }

    /// Advances the clock hand to select the next evictable victim (skipping pinned entries,
    /// and preferring stale entries immediately via `is_stale`).
    fn pop_victim<F>(&mut self, is_stale: F) -> Option<(PackedCoord, bool)>
    where
        F: Fn(PackedCoord) -> bool,
    {
        if self.slots.is_empty() {
            return None;
        }
        // Bound total steps to at most 4 full revolutions (since max ref_bits == 3).
        let max_steps = self.slots.len() * 4 + 1;
        let mut steps = 0usize;
        while steps < max_steps && !self.slots.is_empty() {
            let idx = self.hand % self.slots.len();
            let slot = self.slots[idx];
            if slot.pinned {
                self.hand = (idx + 1) % self.slots.len();
                steps += 1;
                continue;
            }
            if is_stale(slot.coord) {
                self.remove(slot.coord);
                return Some((slot.coord, true));
            }
            if slot.ref_bits == 0 {
                self.remove(slot.coord);
                return Some((slot.coord, false));
            }
            self.slots[idx].ref_bits -= 1;
            self.hand = (idx + 1) % self.slots.len();
            steps += 1;
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Telemetry & Diagnostic Integrity Verification
// ---------------------------------------------------------------------------

/// Live operational metrics for `EpochCacheStore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheTelemetry {
    pub hits: u64,
    pub misses: u64,
    pub stale_epoch_misses: u64,
    pub inserts: u64,
    pub overwrites: u64,
    pub explicit_invalidations: u64,
    pub evictions_budget: u64,
    pub evictions_stale: u64,
    pub cow_tile_clones: u64,
    pub snapshots_taken: u64,
    pub rollbacks_performed: u64,
    pub current_entries: usize,
    pub current_bytes: usize,
    pub peak_bytes: usize,
}

impl CacheTelemetry {
    /// Returns hit ratio in `[0.0, 1.0]`, or `0.0` when no lookups have occurred.
    pub fn hit_ratio(&self) -> f64 {
        let total = self.hits + self.misses + self.stale_epoch_misses;
        if total == 0 {
            0.0
        } else {
            (self.hits as f64) / (total as f64)
        }
    }
}

/// Outcome of an `EpochCacheStore::get` lookup distinguishing live hit vs stale epoch vs miss.
#[derive(Debug, Clone, PartialEq)]
pub enum CacheLookup<'a> {
    Hit(&'a CachedEvalEntry),
    Stale {
        computed_epoch: Epoch,
        invalidated_at: Epoch,
    },
    Miss,
}

/// Result of `EpochCacheStore::verify_invariants`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantReport {
    pub ok: bool,
    pub issues: Vec<String>,
}

// ---------------------------------------------------------------------------
// EpochCacheStore — Primary Multi-Epoch Versioned Cell Evaluation Cache
// ---------------------------------------------------------------------------

/// Multi-epoch versioned cell evaluation cache combining:
/// 1. 64-bit monotonic generation counters (`Epoch`)
/// 2. O(1) dependency-group bitmask + overflow-group + volatile-class invalidation
/// 3. `HierBitTree64`-backed populated-cache range invalidation & 2D spill-footprint detector
/// 4. 2D tiled Copy-on-Write range diff snapshots & O(tiles) rollback
/// 5. Memory-budgeted 2-bit aging CLOCK eviction with cost protection
#[derive(Debug, Clone)]
pub struct EpochCacheStore {
    current_epoch: Epoch,
    /// Last invalidation epoch for each fast dependency group bit `0..64`.
    group_epochs: [Epoch; 64],
    /// Last invalidation epoch for overflow dependency groups `>= 64`.
    overflow_group_epochs: BTreeMap<u32, Epoch>,
    /// Last invalidation epoch per `VolatileClass` (indexed by `VolatileClass::index()`).
    volatile_epochs: [Epoch; 5],
    /// Per-sheet blanket invalidation epoch.
    sheet_epochs: BTreeMap<SheetId, Epoch>,
    /// Active CoW tiled cell storage.
    live_layer: CowTileLayer,
    /// Per-sheet `HierBitTree64` matrix of currently cached cells for O(cached_in_rect) range invalidation.
    cached_bits: BTreeMap<SheetId, SparseColBitMatrix>,
    /// 2D spill-footprint conflict & overlap detector.
    spills: SpillFootprintIndex,
    /// Memory budget & 2-bit aging CLOCK evictor.
    budget: CacheMemoryBudget,
    clock: ClockRing,
    /// Captured Copy-on-Write snapshots keyed by monotonic `SnapshotId`.
    snapshots: BTreeMap<SnapshotId, CowRangeSnapshot>,
    next_snapshot_id: u64,
    telemetry: CacheTelemetry,
}

impl Default for EpochCacheStore {
    fn default() -> Self {
        Self::new(CacheMemoryBudget::default())
    }
}

impl EpochCacheStore {
    /// Creates an empty `EpochCacheStore` with the specified memory budget.
    pub fn new(budget: CacheMemoryBudget) -> Self {
        Self {
            current_epoch: Epoch(1),
            group_epochs: [Epoch::ZERO; 64],
            overflow_group_epochs: BTreeMap::new(),
            volatile_epochs: [Epoch::ZERO; 5],
            sheet_epochs: BTreeMap::new(),
            live_layer: CowTileLayer::default(),
            cached_bits: BTreeMap::new(),
            spills: SpillFootprintIndex::new(),
            budget,
            clock: ClockRing::default(),
            snapshots: BTreeMap::new(),
            next_snapshot_id: 1,
            telemetry: CacheTelemetry::default(),
        }
    }

    /// Returns the current global monotonic epoch.
    #[inline]
    pub const fn current_epoch(&self) -> Epoch {
        self.current_epoch
    }

    /// Advances the global monotonic epoch by 1 and returns the new epoch.
    #[inline]
    pub fn advance_epoch(&mut self) -> Epoch {
        self.current_epoch = self.current_epoch.next();
        self.current_epoch
    }

    /// Returns the active memory budget configuration.
    #[inline]
    pub const fn budget(&self) -> CacheMemoryBudget {
        self.budget
    }

    /// Updates the memory budget and immediately enforces eviction if currently over budget.
    pub fn set_budget(&mut self, budget: CacheMemoryBudget) {
        self.budget = budget;
        self.enforce_budget();
    }

    /// Returns live telemetry counters.
    #[inline]
    pub const fn telemetry(&self) -> CacheTelemetry {
        self.telemetry
    }

    /// Accesses the `HierBitTree64`-backed 2D spill-footprint conflict detector.
    #[inline]
    pub fn spills(&self) -> &SpillFootprintIndex {
        &self.spills
    }

    /// Mutably accesses the 2D spill-footprint conflict detector.
    #[inline]
    pub fn spills_mut(&mut self) -> &mut SpillFootprintIndex {
        &mut self.spills
    }

    // -----------------------------------------------------------------------
    // O(1) / O(popcnt) Dependency-Group, Sheet & Volatility Invalidation
    // -----------------------------------------------------------------------

    /// Invalidates all cached formulas tagged with any bit set in `mask` in O(popcnt).
    pub fn invalidate_dep_mask(&mut self, mask: DepGroupMask) -> Epoch {
        let ep = self.advance_epoch();
        let mut bits = mask.0;
        while bits != 0 {
            let idx = bits.trailing_zeros() as usize;
            self.group_epochs[idx] = ep;
            bits &= bits - 1;
        }
        ep
    }

    /// Invalidates a single dependency group ID (supports both fast `0..64` and overflow `>= 64`).
    pub fn invalidate_dep_group(&mut self, group_id: u32) -> Epoch {
        let ep = self.advance_epoch();
        if group_id < 64 {
            self.group_epochs[group_id as usize] = ep;
        } else {
            self.overflow_group_epochs.insert(group_id, ep);
        }
        ep
    }

    /// Invalidates all formulas of a specific `VolatileClass` (e.g. `TimeDependent` or `RandomSeed`).
    pub fn invalidate_volatile_class(&mut self, class: VolatileClass) -> Epoch {
        let ep = self.advance_epoch();
        if class != VolatileClass::Pure {
            self.volatile_epochs[class.index()] = ep;
        }
        ep
    }

    /// Invalidates all volatile classes (`RecalcAlways`, `TimeDependent`, `RandomSeed`, `ExternalLink`).
    pub fn invalidate_all_volatiles(&mut self) -> Epoch {
        let ep = self.advance_epoch();
        for idx in 1..self.volatile_epochs.len() {
            self.volatile_epochs[idx] = ep;
        }
        ep
    }

    /// Marks an entire sheet invalidated in O(1) without scanning its entries.
    pub fn invalidate_sheet(&mut self, sheet: SheetId) -> Epoch {
        let ep = self.advance_epoch();
        self.sheet_epochs.insert(sheet, ep);
        ep
    }

    /// Computes the newest invalidation epoch affecting `(sheet, dep_tag)`.
    /// An entry is fresh iff `entry.computed_epoch >= latest_invalidation_epoch` (strictly:
    /// `latest_invalidation_epoch <= entry.computed_epoch`, since invalidations always advance epoch).
    fn latest_invalidation_for(&self, sheet: SheetId, dep_tag: &DependencyTag) -> Epoch {
        let mut latest = self
            .sheet_epochs
            .get(&sheet)
            .copied()
            .unwrap_or(Epoch::ZERO);

        if dep_tag.volatile != VolatileClass::Pure {
            let v_ep = self.volatile_epochs[dep_tag.volatile.index()];
            if v_ep > latest {
                latest = v_ep;
            }
        }

        let mut bits = dep_tag.mask.0;
        while bits != 0 {
            let idx = bits.trailing_zeros() as usize;
            let g_ep = self.group_epochs[idx];
            if g_ep > latest {
                latest = g_ep;
            }
            bits &= bits - 1;
        }

        for &ov in &dep_tag.overflow_groups {
            if let Some(&ov_ep) = self.overflow_group_epochs.get(&ov) {
                if ov_ep > latest {
                    latest = ov_ep;
                }
            }
        }
        latest
    }

    /// Tests whether a cached entry at `sheet` is still valid under current invalidation epochs.
    #[inline]
    fn is_entry_valid(&self, sheet: SheetId, entry: &CachedEvalEntry) -> bool {
        let inv = self.latest_invalidation_for(sheet, &entry.dep_tag);
        inv <= entry.computed_epoch
    }

    // -----------------------------------------------------------------------
    // Read, Write, Compute & HierBitTree64 Range Invalidation
    // -----------------------------------------------------------------------

    /// Inserts or updates a cached cell evaluation stamped with `self.current_epoch`.
    /// Automatically maintains byte accounting, `HierBitTree64` occupancy bits, CLOCK ring,
    /// and memory budget enforcement.
    #[allow(clippy::too_many_arguments)]
    pub fn put(
        &mut self,
        sheet: SheetId,
        addr: CellAddr,
        value: CellValue,
        dep_tag: DependencyTag,
        spill_rect: Option<CellRect>,
        eval_cost_us: u32,
        pinned: bool,
    ) -> Epoch {
        let ep = self.current_epoch;
        let entry = CachedEvalEntry::new(value, ep, dep_tag, spill_rect, eval_cost_us, pinned);
        let new_bytes = entry.approx_bytes;
        let coord = addr.pack(sheet);

        let (prev, cloned) = self.live_layer.insert(sheet, addr, entry);
        if cloned {
            self.telemetry.cow_tile_clones += 1;
        }

        if let Some(old) = prev {
            self.telemetry.current_bytes = self
                .telemetry
                .current_bytes
                .saturating_sub(old.approx_bytes);
            self.telemetry.overwrites += 1;
        } else {
            self.telemetry.current_entries += 1;
            self.telemetry.inserts += 1;
            self.cached_bits
                .entry(sheet)
                .or_default()
                .insert(addr.row, addr.col);
        }

        self.telemetry.current_bytes += new_bytes;
        if self.telemetry.current_bytes > self.telemetry.peak_bytes {
            self.telemetry.peak_bytes = self.telemetry.current_bytes;
        }

        let initial_ref = if eval_cost_us >= self.budget.cost_protect_threshold_us {
            3
        } else {
            1
        };
        self.clock.touch(coord, initial_ref, pinned);
        self.enforce_budget();
        ep
    }

    /// Looks up a cell evaluation, performing O(popcnt) epoch freshness validation and updating
    /// CLOCK aging bits on hit.
    pub fn get(&mut self, sheet: SheetId, addr: CellAddr) -> CacheLookup<'_> {
        let (inv_check, is_stale_info) = match self.live_layer.get(sheet, addr) {
            None => {
                self.telemetry.misses += 1;
                return CacheLookup::Miss;
            }
            Some(entry) => {
                let inv = self.latest_invalidation_for(sheet, &entry.dep_tag);
                if inv > entry.computed_epoch {
                    (false, Some((entry.computed_epoch, inv)))
                } else {
                    (true, None)
                }
            }
        };

        if !inv_check {
            self.telemetry.stale_epoch_misses += 1;
            if let Some((computed_epoch, invalidated_at)) = is_stale_info {
                return CacheLookup::Stale {
                    computed_epoch,
                    invalidated_at,
                };
            }
            return CacheLookup::Miss;
        }

        self.telemetry.hits += 1;
        let coord = addr.pack(sheet);
        self.clock.mark_hit(coord);

        match self.live_layer.get(sheet, addr) {
            Some(entry) => CacheLookup::Hit(entry),
            None => CacheLookup::Miss,
        }
    }

    /// Read-only freshness-checked lookup (does not update CLOCK bits or telemetry).
    pub fn peek_fresh(&self, sheet: SheetId, addr: CellAddr) -> Option<&CachedEvalEntry> {
        let entry = self.live_layer.get(sheet, addr)?;
        if self.is_entry_valid(sheet, entry) {
            Some(entry)
        } else {
            None
        }
    }

    /// Returns a fresh cached value or computes, stores, and returns it via `compute`.
    pub fn get_or_compute<F>(
        &mut self,
        sheet: SheetId,
        addr: CellAddr,
        dep_tag: DependencyTag,
        eval_cost_us: u32,
        compute: F,
    ) -> CellValue
    where
        F: FnOnce() -> CellValue,
    {
        if let CacheLookup::Hit(entry) = self.get(sheet, addr) {
            if dep_tag.formula_fingerprint == 0
                || entry.dep_tag.formula_fingerprint == dep_tag.formula_fingerprint
            {
                return entry.value.clone();
            }
        }
        let val = compute();
        self.put(sheet, addr, val.clone(), dep_tag, None, eval_cost_us, false);
        val
    }

    /// Batch lookup across a slice of `(SheetId, CellAddr)` coordinates returning fresh values.
    pub fn batch_get(&mut self, coords: &[(SheetId, CellAddr)]) -> Vec<Option<CellValue>> {
        let mut out = Vec::with_capacity(coords.len());
        for &(sheet, addr) in coords {
            match self.get(sheet, addr) {
                CacheLookup::Hit(e) => out.push(Some(e.value.clone())),
                _ => out.push(None),
            }
        }
        out
    }

    /// Explicitly removes a single cached entry and updates byte accounting + `HierBitTree64`.
    pub fn remove(&mut self, sheet: SheetId, addr: CellAddr) -> Option<CachedEvalEntry> {
        let (removed, cloned) = self.live_layer.remove(sheet, addr);
        if cloned {
            self.telemetry.cow_tile_clones += 1;
        }
        if let Some(entry) = removed {
            self.telemetry.current_entries = self.telemetry.current_entries.saturating_sub(1);
            self.telemetry.current_bytes = self
                .telemetry
                .current_bytes
                .saturating_sub(entry.approx_bytes);
            self.telemetry.explicit_invalidations += 1;
            if let Some(mat) = self.cached_bits.get_mut(&sheet) {
                mat.remove(addr.row, addr.col);
            }
            self.clock.remove(addr.pack(sheet));
            return Some(entry);
        }
        None
    }

    /// Invalidates (removes) every cached cell inside `rect` on `sheet` using `HierBitTree64`
    /// TZCNT iteration, visiting ONLY actually cached cells in O(cached_in_rect) even for
    /// full-column `A1:A1048576` ranges.
    ///
    /// Also returns any active dynamic-array spill anchors intersecting `rect`.
    pub fn invalidate_rect(&mut self, sheet: SheetId, rect: CellRect) -> (usize, Vec<CellAddr>) {
        let mut to_remove = Vec::new();
        if let Some(mat) = self.cached_bits.get(&sheet) {
            for col in rect.min_col..=rect.max_col {
                if let Some(tree) = mat.column_tree(col) {
                    if tree.count_in_range(rect.min_row, rect.max_row) == 0 {
                        continue;
                    }
                    for row in tree.iter_range(rect.min_row, rect.max_row) {
                        to_remove.push(CellAddr { row, col });
                    }
                }
            }
        }
        let mut removed_count = 0usize;
        for addr in to_remove {
            if self.remove(sheet, addr).is_some() {
                removed_count += 1;
            }
        }

        let affected_spills: Vec<CellAddr> = self
            .spills
            .query_spills_intersecting(sheet, rect)
            .into_iter()
            .map(|fp| fp.anchor)
            .collect();

        (removed_count, affected_spills)
    }

    /// Pins or unpins a cached entry against budget eviction.
    pub fn set_pinned(&mut self, sheet: SheetId, addr: CellAddr, pinned: bool) -> bool {
        let (entry_opt, cloned) = self.live_layer.get_mut(sheet, addr);
        if cloned {
            self.telemetry.cow_tile_clones += 1;
        }
        let Some(entry) = entry_opt else {
            return false;
        };
        entry.pinned = pinned;
        self.clock.touch(addr.pack(sheet), 2, pinned);
        true
    }

    // -----------------------------------------------------------------------
    // Memory-Budget Enforcement & Stale Compaction
    // -----------------------------------------------------------------------

    /// Evicts stale and then cold entries via the 2-bit aging CLOCK hand until both byte count
    /// and entry count satisfy `self.budget`.
    pub fn enforce_budget(&mut self) -> usize {
        if self.telemetry.current_bytes <= self.budget.max_bytes
            && self.telemetry.current_entries <= self.budget.max_entries
        {
            return 0;
        }

        let target_bytes = self.budget.low_watermark_bytes.min(self.budget.max_bytes);
        let target_entries = self.budget.max_entries;
        let mut evicted = 0usize;

        while self.telemetry.current_bytes > target_bytes
            || self.telemetry.current_entries > target_entries
        {
            // Collect victim using immutable closure over `live_layer` & epoch tables
            let victim = {
                let layer = &self.live_layer;
                let sheet_epochs = &self.sheet_epochs;
                let group_epochs = &self.group_epochs;
                let overflow_epochs = &self.overflow_group_epochs;
                let vol_epochs = &self.volatile_epochs;

                self.clock.pop_victim(|coord| {
                    let s = coord.sheet();
                    let a = coord.addr();
                    match layer.get(s, a) {
                        None => true,
                        Some(e) => {
                            let mut latest = sheet_epochs.get(&s).copied().unwrap_or(Epoch::ZERO);
                            if e.dep_tag.volatile != VolatileClass::Pure {
                                latest = latest.max(vol_epochs[e.dep_tag.volatile.index()]);
                            }
                            let mut bits = e.dep_tag.mask.0;
                            while bits != 0 {
                                let idx = bits.trailing_zeros() as usize;
                                latest = latest.max(group_epochs[idx]);
                                bits &= bits - 1;
                            }
                            for &ov in &e.dep_tag.overflow_groups {
                                if let Some(&ov_ep) = overflow_epochs.get(&ov) {
                                    latest = latest.max(ov_ep);
                                }
                            }
                            latest > e.computed_epoch
                        }
                    }
                })
            };

            let Some((coord, was_stale)) = victim else {
                break; // All remaining entries are pinned
            };
            let s = coord.sheet();
            let a = coord.addr();
            let (removed, cloned) = self.live_layer.remove(s, a);
            if cloned {
                self.telemetry.cow_tile_clones += 1;
            }
            if let Some(entry) = removed {
                self.telemetry.current_entries = self.telemetry.current_entries.saturating_sub(1);
                self.telemetry.current_bytes = self
                    .telemetry
                    .current_bytes
                    .saturating_sub(entry.approx_bytes);
                if let Some(mat) = self.cached_bits.get_mut(&s) {
                    mat.remove(a.row, a.col);
                }
                if was_stale {
                    self.telemetry.evictions_stale += 1;
                } else {
                    self.telemetry.evictions_budget += 1;
                }
                evicted += 1;
            }
        }
        evicted
    }

    /// Compaction sweep removing all unpinned entries whose `computed_epoch` is stale under
    /// current dependency/sheet/volatile epochs.
    pub fn sweep_stale_entries(&mut self) -> usize {
        let mut stale_coords = Vec::new();
        for (&tkey, tile) in &self.live_layer.tiles {
            for (&off, entry) in &tile.cells {
                if !entry.pinned && !self.is_entry_valid(tkey.sheet, entry) {
                    stale_coords.push((tkey.sheet, addr_from_tile_offset(tkey, off)));
                }
            }
        }
        let mut removed_count = 0usize;
        for (sheet, addr) in stale_coords {
            let (removed, cloned) = self.live_layer.remove(sheet, addr);
            if cloned {
                self.telemetry.cow_tile_clones += 1;
            }
            if let Some(entry) = removed {
                self.telemetry.current_entries = self.telemetry.current_entries.saturating_sub(1);
                self.telemetry.current_bytes = self
                    .telemetry
                    .current_bytes
                    .saturating_sub(entry.approx_bytes);
                self.telemetry.evictions_stale += 1;
                if let Some(mat) = self.cached_bits.get_mut(&sheet) {
                    mat.remove(addr.row, addr.col);
                }
                self.clock.remove(addr.pack(sheet));
                removed_count += 1;
            }
        }
        removed_count
    }

    // -----------------------------------------------------------------------
    // Copy-on-Write Snapshots, Diffs, Patches & O(tiles) Rollback
    // -----------------------------------------------------------------------

    /// Captures an O(active_tiles) Copy-on-Write snapshot sharing all unmodified 64x16 tiles
    /// via `Arc` reference counting (zero cell data copied).
    pub fn take_snapshot(&mut self, label: impl Into<String>) -> SnapshotId {
        let id = SnapshotId(self.next_snapshot_id);
        self.next_snapshot_id += 1;
        let snap = CowRangeSnapshot {
            id,
            epoch: self.current_epoch,
            label: label.into(),
            layer: self.live_layer.clone(),
            entry_count: self.telemetry.current_entries,
            total_bytes: self.telemetry.current_bytes,
        };
        self.snapshots.insert(id, snap);
        self.telemetry.snapshots_taken += 1;
        id
    }

    /// Retrieves a previously captured snapshot by ID.
    pub fn get_snapshot(&self, id: SnapshotId) -> Option<&CowRangeSnapshot> {
        self.snapshots.get(&id)
    }

    /// Drops a snapshot, releasing its `Arc` tile references so unique tiles avoid future CoW clones.
    pub fn drop_snapshot(&mut self, id: SnapshotId) -> bool {
        self.snapshots.remove(&id).is_some()
    }

    /// Returns total number of retained snapshots.
    #[inline]
    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }

    /// Computes a full cell-level diff between two captured snapshots, skipping identical
    /// `Arc::ptr_eq` tiles in O(1).
    pub fn diff_snapshots(&self, base: SnapshotId, target: SnapshotId) -> Option<RangeDiffReport> {
        let b = self.snapshots.get(&base)?;
        let t = self.snapshots.get(&target)?;
        Some(diff_tile_layers(&b.layer, &t.layer, None))
    }

    /// Computes a cell-level diff between two captured snapshots restricted to `(sheet, rect)`.
    pub fn diff_snapshots_in_rect(
        &self,
        base: SnapshotId,
        target: SnapshotId,
        sheet: SheetId,
        rect: CellRect,
    ) -> Option<RangeDiffReport> {
        let b = self.snapshots.get(&base)?;
        let t = self.snapshots.get(&target)?;
        Some(diff_tile_layers(&b.layer, &t.layer, Some((sheet, rect))))
    }

    /// Computes a cell-level diff between a captured snapshot `base` and the current live cache.
    pub fn diff_snapshot_to_live(&self, base: SnapshotId) -> Option<RangeDiffReport> {
        let b = self.snapshots.get(&base)?;
        Some(diff_tile_layers(&b.layer, &self.live_layer, None))
    }

    /// Computes a diff between a captured snapshot `base` and the live cache within `(sheet, rect)`.
    pub fn diff_snapshot_to_live_in_rect(
        &self,
        base: SnapshotId,
        sheet: SheetId,
        rect: CellRect,
    ) -> Option<RangeDiffReport> {
        let b = self.snapshots.get(&base)?;
        Some(diff_tile_layers(
            &b.layer,
            &self.live_layer,
            Some((sheet, rect)),
        ))
    }

    /// Rolls back the live cache state to a previously captured Copy-on-Write snapshot, rebuilding
    /// the `HierBitTree64` occupancy index and CLOCK ring cleanly.
    pub fn rollback_to_snapshot(&mut self, id: SnapshotId) -> bool {
        let Some(snap) = self.snapshots.get(&id).cloned() else {
            return false;
        };
        self.live_layer = snap.layer;
        self.cached_bits.clear();
        self.clock.clear();

        let mut entries = 0usize;
        let mut bytes = 0usize;
        for (&tkey, tile) in &self.live_layer.tiles {
            let mat = self.cached_bits.entry(tkey.sheet).or_default();
            for (&off, entry) in &tile.cells {
                let addr = addr_from_tile_offset(tkey, off);
                mat.insert(addr.row, addr.col);
                let ref_bits = if entry.eval_cost_us >= self.budget.cost_protect_threshold_us {
                    3
                } else {
                    1
                };
                self.clock
                    .touch(addr.pack(tkey.sheet), ref_bits, entry.pinned);
                entries += 1;
                bytes += entry.approx_bytes;
            }
        }
        self.telemetry.current_entries = entries;
        self.telemetry.current_bytes = bytes;
        self.telemetry.rollbacks_performed += 1;
        true
    }

    /// Applies a sequence of `CellCacheDelta` records onto the live cache (e.g. replaying a
    /// snapshot diff patch), advancing the epoch once and returning the number of cells mutated.
    pub fn apply_diff_patch(&mut self, deltas: &[CellCacheDelta]) -> usize {
        self.advance_epoch();
        let mut applied = 0usize;
        for delta in deltas {
            match &delta.after {
                Some(val) => {
                    self.put(
                        delta.sheet,
                        delta.addr,
                        val.clone(),
                        DependencyTag::default(),
                        None,
                        0,
                        false,
                    );
                    applied += 1;
                }
                None => {
                    if self.remove(delta.sheet, delta.addr).is_some() {
                        applied += 1;
                    }
                }
            }
        }
        applied
    }

    // -----------------------------------------------------------------------
    // Diagnostics & Invariant Verification
    // -----------------------------------------------------------------------

    /// Verifies all internal data-structure invariants:
    /// - Tile entry count == `telemetry.current_entries` == `clock.len()` == `cached_bits.total_set()`
    /// - Exact sum of `entry.approx_bytes` == `telemetry.current_bytes`
    /// - Every tile cell is present in `cached_bits` and vice versa
    pub fn verify_invariants(&self) -> InvariantReport {
        let mut issues = Vec::new();
        let mut counted_entries = 0usize;
        let mut counted_bytes = 0usize;

        for (&tkey, tile) in &self.live_layer.tiles {
            if tile.cells.is_empty() {
                issues.push(format!("empty CoW tile retained at {:?}", tkey));
            }
            for (&off, entry) in &tile.cells {
                counted_entries += 1;
                counted_bytes += entry.approx_bytes;
                let addr = addr_from_tile_offset(tkey, off);
                let in_bits = self
                    .cached_bits
                    .get(&tkey.sheet)
                    .map(|m| m.contains(addr.row, addr.col))
                    .unwrap_or(false);
                if !in_bits {
                    issues.push(format!(
                        "cell {:?}@{:?} missing from HierBitTree64 cached_bits",
                        tkey.sheet, addr
                    ));
                }
                let packed = addr.pack(tkey.sheet);
                if !self.clock.index.contains_key(&packed) {
                    issues.push(format!(
                        "cell {:?}@{:?} missing from CLOCK ring",
                        tkey.sheet, addr
                    ));
                }
            }
        }

        let bit_total: u64 = self.cached_bits.values().map(|m| m.total_set()).sum();
        if counted_entries != self.telemetry.current_entries {
            issues.push(format!(
                "entry count mismatch: tiles={} telemetry={}",
                counted_entries, self.telemetry.current_entries
            ));
        }
        if counted_bytes != self.telemetry.current_bytes {
            issues.push(format!(
                "byte count mismatch: tiles={} telemetry={}",
                counted_bytes, self.telemetry.current_bytes
            ));
        }
        if counted_entries != self.clock.len() {
            issues.push(format!(
                "clock ring count mismatch: tiles={} clock={}",
                counted_entries,
                self.clock.len()
            ));
        }
        if bit_total as usize != counted_entries {
            issues.push(format!(
                "HierBitTree64 bit count mismatch: tiles={} bits={}",
                counted_entries, bit_total
            ));
        }

        InvariantReport {
            ok: issues.is_empty(),
            issues,
        }
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(r: u32, c: u16) -> CellAddr {
        CellAddr::new(r, c).expect("valid addr")
    }

    #[test]
    fn epoch_dep_group_bitmask_and_volatile_invalidation() {
        let mut store = EpochCacheStore::default();
        let s0 = SheetId(0);

        let mut tag_a =
            DependencyTag::pure(DepGroupMask::single(3).union(DepGroupMask::single(17)));
        tag_a.add_group(120); // overflow group
        store.put(
            s0,
            addr(1, 1),
            CellValue::Number(42.0),
            tag_a,
            None,
            10,
            false,
        );

        let tag_b = DependencyTag::pure(DepGroupMask::single(5))
            .with_volatile(VolatileClass::TimeDependent);
        store.put(
            s0,
            addr(1, 2),
            CellValue::Number(100.0),
            tag_b,
            None,
            10,
            false,
        );

        // Both hit initially
        assert!(matches!(store.get(s0, addr(1, 1)), CacheLookup::Hit(_)));
        assert!(matches!(store.get(s0, addr(1, 2)), CacheLookup::Hit(_)));

        // Invalidate unrelated group 9 -> both remain fresh
        store.invalidate_dep_group(9);
        assert!(matches!(store.get(s0, addr(1, 1)), CacheLookup::Hit(_)));
        assert!(matches!(store.get(s0, addr(1, 2)), CacheLookup::Hit(_)));

        // Invalidate bitmask containing group 17 -> (1,1) goes Stale, (1,2) stays Hit!
        store.invalidate_dep_mask(DepGroupMask::single(17).union(DepGroupMask::single(63)));
        assert!(matches!(
            store.get(s0, addr(1, 1)),
            CacheLookup::Stale { .. }
        ));
        assert!(matches!(store.get(s0, addr(1, 2)), CacheLookup::Hit(_)));

        // Recompute (1,1) at new epoch -> fresh again
        let mut tag_a2 = DependencyTag::pure(DepGroupMask::single(3));
        tag_a2.add_group(120);
        store.put(
            s0,
            addr(1, 1),
            CellValue::Number(99.0),
            tag_a2,
            None,
            10,
            false,
        );
        assert!(matches!(store.get(s0, addr(1, 1)), CacheLookup::Hit(_)));

        // Invalidate overflow group 120 -> (1,1) becomes Stale
        store.invalidate_dep_group(120);
        assert!(matches!(
            store.get(s0, addr(1, 1)),
            CacheLookup::Stale { .. }
        ));

        // Invalidate TimeDependent volatiles -> (1,2) becomes Stale
        store.invalidate_volatile_class(VolatileClass::TimeDependent);
        assert!(matches!(
            store.get(s0, addr(1, 2)),
            CacheLookup::Stale { .. }
        ));

        // Sweep removes both stale entries
        assert_eq!(store.sweep_stale_entries(), 2);
        assert!(store.verify_invariants().ok);
    }

    #[test]
    fn hier_bit_tree_spill_conflict_detection_resize_and_ownership() {
        let mut idx = SpillFootprintIndex::new();
        let s0 = SheetId(0);

        // Place a static blocker at C5 (row 5, col 3) and anchor at B2 (row 2, col 2)
        idx.set_static_occupied(s0, addr(2, 2), true); // anchor itself MUST NOT block its own spill
        idx.set_static_occupied(s0, addr(5, 3), true);

        // 5x3 spill from B2 covers B2:D6 -> blocked by C5
        let rep = idx.detect_conflicts(s0, addr(2, 2), 5, 3, 10);
        assert!(rep.has_conflicts());
        assert_eq!(rep.static_blocker_count(), 1);
        assert!(matches!(
            &rep.conflicts[0],
            SpillConflictKind::StaticCellsBlocking(v) if v == &vec![addr(5, 3)]
        ));

        // Clear C5 -> spill registers cleanly!
        idx.set_static_occupied(s0, addr(5, 3), false);
        let fp = idx
            .register_or_resize_spill(s0, addr(2, 2), 5, 3, Epoch(1), 0xABCD)
            .expect("spill should succeed");
        assert_eq!(fp.rect, CellRect::new(2, 2, 6, 4).expect("rect"));
        assert_eq!(
            idx.owner_of_cell(s0, addr(4, 3)).map(|f| f.anchor),
            Some(addr(2, 2))
        );
        assert_eq!(idx.owner_of_cell(s0, addr(7, 4)), None);

        // Second spill at D4:F8 overlaps B2:D6 at D4:D6!
        let rep2 = idx.register_or_resize_spill(s0, addr(4, 4), 5, 3, Epoch(2), 0x1234);
        let err = rep2.expect_err("must detect overlap");
        assert_eq!(err.overlapping_anchors(), vec![addr(2, 2)]);

        // Out-of-bounds spill near row 1,048,576 is caught cleanly
        let oob = idx.detect_conflicts(s0, addr(EXCEL_MAX_ROWS, 1), 2, 1, 10);
        assert!(matches!(
            oob.conflicts.first(),
            Some(SpillConflictKind::OutOfSheetBounds { .. })
        ));

        // Shrink first spill from B2:D6 to B2:C3 -> D4:F8 can now materialize!
        idx.register_or_resize_spill(s0, addr(2, 2), 2, 2, Epoch(3), 0xABCD)
            .expect("shrink spill");
        assert_eq!(idx.owner_of_cell(s0, addr(5, 3)), None);
        idx.register_or_resize_spill(s0, addr(4, 4), 5, 3, Epoch(3), 0x1234)
            .expect("non-overlapping spill now succeeds");

        // Query spills intersecting C2:E5 returns both anchors
        let hit = idx.query_spills_intersecting(s0, CellRect::new(2, 3, 5, 5).expect("rect"));
        assert_eq!(hit.len(), 2);

        // Unregister first spill
        assert!(idx.unregister_spill(s0, addr(2, 2)).is_some());
        assert_eq!(idx.active_spill_count(), 1);
    }

    #[test]
    fn cow_tiled_snapshots_skip_shared_tiles_and_support_rollback_and_patch() {
        let mut store = EpochCacheStore::default();
        let s0 = SheetId(0);

        // Populate 4 distinct tiles across wide rows/cols
        for tile_r in 0..4u32 {
            let row = tile_r * COW_TILE_ROWS + 1;
            store.put(
                s0,
                addr(row, 1),
                CellValue::Number((tile_r + 1) as f64 * 10.0),
                DependencyTag::default(),
                None,
                5,
                false,
            );
        }

        let snap1 = store.take_snapshot("baseline");
        assert_eq!(store.get_snapshot(snap1).expect("snap1").tile_count(), 4);

        // Mutate ONLY 1 tile (row 1, col 1) and add a cell in tile 0 (row 2, col 2)
        store.advance_epoch();
        store.put(
            s0,
            addr(1, 1),
            CellValue::Number(999.0),
            DependencyTag::default(),
            None,
            5,
            false,
        );
        store.put(
            s0,
            addr(2, 2),
            CellValue::Text("added".into()),
            DependencyTag::default(),
            None,
            5,
            false,
        );
        let snap2 = store.take_snapshot("after-edit");

        let diff = store.diff_snapshots(snap1, snap2).expect("diff");
        // 3 of the 4 tiles were untouched and skipped in O(1) via Arc::ptr_eq!
        assert_eq!(diff.tiles_skipped_shared, 3);
        assert_eq!(diff.tiles_inspected, 1);
        assert_eq!(diff.modified_count, 1);
        assert_eq!(diff.added_count, 1);
        assert_eq!(diff.removed_count, 0);
        assert_eq!(
            diff.changed_bounds_by_sheet.get(&s0),
            Some(&CellRect::new(1, 1, 2, 2).expect("rect"))
        );

        // Rollback to snap1 restores exact original values
        assert!(store.rollback_to_snapshot(snap1));
        assert!(store.verify_invariants().ok);
        assert_eq!(
            store.peek_fresh(s0, addr(1, 1)).map(|e| &e.value),
            Some(&CellValue::Number(10.0))
        );
        assert!(store.peek_fresh(s0, addr(2, 2)).is_none());

        // Re-apply the captured diff patch forward!
        assert_eq!(store.apply_diff_patch(&diff.deltas), 2);
        assert_eq!(
            store.peek_fresh(s0, addr(1, 1)).map(|e| &e.value),
            Some(&CellValue::Number(999.0))
        );
        assert_eq!(
            store.peek_fresh(s0, addr(2, 2)).map(|e| &e.value),
            Some(&CellValue::Text("added".into()))
        );
        assert!(store.verify_invariants().ok);
    }

    #[test]
    fn memory_budgeted_clock_eviction_protects_pinned_and_high_cost_cells() {
        // Tight budget allowing ~12 small entries
        let mut budget = CacheMemoryBudget::with_limits(4_096, 12);
        budget.cost_protect_threshold_us = 200;
        let mut store = EpochCacheStore::new(budget);
        let s0 = SheetId(0);

        // Insert 1 pinned cell and 1 expensive formula cell
        store.put(
            s0,
            addr(1, 1),
            CellValue::Number(1.0),
            DependencyTag::default(),
            None,
            10,
            true, // pinned
        );
        store.put(
            s0,
            addr(2, 1),
            CellValue::Number(2.0),
            DependencyTag::default(),
            None,
            500, // expensive -> starts with ref_bits = 3
            false,
        );

        // Flood with 25 cheap cells to force multiple CLOCK eviction sweeps
        for r in 3..=27u32 {
            // Keep touching expensive cell periodically
            if r % 6 == 0 {
                let _ = store.get(s0, addr(2, 1));
            }
            store.put(
                s0,
                addr(r, 1),
                CellValue::Text(format!("payload-row-{:04}", r)),
                DependencyTag::default(),
                None,
                5,
                false,
            );
        }

        let tel = store.telemetry();
        assert!(tel.current_entries <= 12);
        assert!(tel.current_bytes <= 4_096);
        assert!(tel.evictions_budget > 0);
        // Pinned cell and expensive touched cell both survived budget pressure
        assert!(store.peek_fresh(s0, addr(1, 1)).is_some());
        assert!(store.peek_fresh(s0, addr(2, 1)).is_some());
        assert!(store.verify_invariants().ok);
    }

    #[test]
    fn hier_bit_tree_wide_range_invalidation_handles_1m_rows_instantly() {
        let mut store = EpochCacheStore::default();
        let s0 = SheetId(0);
        let sparse_rows = [1u32, 64, 4_096, 262_144, 500_000, 1_048_576];
        for &r in &sparse_rows {
            store.put(
                s0,
                addr(r, 1),
                CellValue::Number(r as f64),
                DependencyTag::default(),
                None,
                5,
                false,
            );
        }
        // Also populate column 2 so we verify isolation
        store.put(
            s0,
            addr(500_000, 2),
            CellValue::Number(99.0),
            DependencyTag::default(),
            None,
            5,
            false,
        );

        // Invalidate full column A (`A1:A1048576`)
        let (removed, _) =
            store.invalidate_rect(s0, CellRect::new(1, 1, EXCEL_MAX_ROWS, 1).expect("rect"));
        assert_eq!(removed, sparse_rows.len());
        assert!(store.peek_fresh(s0, addr(500_000, 2)).is_some());
        assert!(store.verify_invariants().ok);
    }
}
