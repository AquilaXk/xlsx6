use super::*;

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
    /// Candidate spill extends beyond ECMA-376's `1_048_576 x 16_384` sheet boundaries.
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
pub(super) struct SheetSpillState {
    /// Occupied static/formula cells (non-spill-ghost cells that block incoming spills).
    pub(super) occupied_static: SparseColBitMatrix,
    /// Union of all active spill body cells (excluding anchors, or including full rect minus anchor).
    /// We store the FULL spill rect (including anchor) in `spill_body_bits` for fast intersection
    /// queries, and resolve exact ownership via `active_spills` + `col_to_anchors`.
    pub(super) spill_body_bits: SparseColBitMatrix,
    /// Active spills keyed by anchor coordinate.
    pub(super) active_spills: BTreeMap<CellAddr, SpillFootprint>,
    /// Secondary column index mapping `col -> set of anchors whose spill spans `col``
    /// for O(overlapping_spills_in_cols) ownership resolution without scanning unrelated columns.
    pub(super) col_anchors: BTreeMap<u16, Vec<CellAddr>>,
}

impl SheetSpillState {
    pub(super) fn set_rect_bits(matrix: &mut SparseColBitMatrix, rect: CellRect, value: bool) {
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
    pub(super) fn set_row_span_word_fast(
        tree: &mut HierBitTree64,
        min_row: u32,
        max_row: u32,
        set: bool,
    ) {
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

    pub(super) fn rebuild_col_spill_bits(&mut self, col: u16) {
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

    pub(super) fn add_anchor_to_cols(&mut self, anchor: CellAddr, rect: CellRect) {
        for col in rect.min_col..=rect.max_col {
            let list = self.col_anchors.entry(col).or_default();
            if !list.contains(&anchor) {
                list.push(anchor);
            }
        }
    }

    pub(super) fn remove_anchor_from_cols(&mut self, anchor: CellAddr, rect: CellRect) {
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
    /// overflow spreadsheet sheet bounds, collide with occupied static cells, or overlap any other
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
pub(super) fn rect_intersection(a: CellRect, b: CellRect) -> Option<CellRect> {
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
