use super::*;

// ---------------------------------------------------------------------------
// 2D Tiled Copy-on-Write Range Diff Snapshots
// ---------------------------------------------------------------------------

/// Tile dimensions: 64 rows x 16 columns (1,024 cells per tile).
///
/// Tiling keeps CoW structural sharing compact: a 1-cell edit on a 500,000-cell workbook
/// copies only a single tile via `Arc::make_mut`, and diffing two snapshots skips unchanged
/// tiles in O(1) via `Arc::ptr_eq`.
pub(super) const COW_TILE_ROWS: u32 = 64;
pub(super) const COW_TILE_COLS: u16 = 16;

/// Unique identifier for a captured Copy-on-Write snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotId(pub u64);

/// Coordinates of a 64x16 CoW tile on a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct TileKey {
    pub(super) sheet: SheetId,
    pub(super) tile_row: u32,
    pub(super) tile_col: u16,
}

impl TileKey {
    #[inline]
    pub(super) fn from_coord(sheet: SheetId, addr: CellAddr) -> Self {
        Self {
            sheet,
            tile_row: (addr.row - 1) / COW_TILE_ROWS,
            tile_col: (addr.col - 1) / COW_TILE_COLS,
        }
    }

    #[inline]
    pub(super) fn bounding_rect(self) -> CellRect {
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
pub(super) fn local_tile_offset(addr: CellAddr) -> u16 {
    let lr = ((addr.row - 1) % COW_TILE_ROWS) as u16;
    let lc = (addr.col - 1) % COW_TILE_COLS;
    (lr << 4) | lc
}

#[inline]
pub(super) fn addr_from_tile_offset(tile: TileKey, offset: u16) -> CellAddr {
    let lr = (offset >> 4) as u32;
    let lc = offset & 0x0F;
    CellAddr {
        row: tile.tile_row * COW_TILE_ROWS + lr + 1,
        col: tile.tile_col * COW_TILE_COLS + lc + 1,
    }
}

/// Immutable-when-shared 64x16 tile storing cached cell entries.
#[derive(Debug, Clone, Default)]
pub(super) struct CowCacheTile {
    pub(super) cells: BTreeMap<u16, CachedEvalEntry>,
}

/// Copy-on-Write tiled layer backing `EpochCacheStore` and all captured snapshots.
#[derive(Debug, Clone, Default)]
pub(super) struct CowTileLayer {
    pub(super) tiles: BTreeMap<TileKey, Arc<CowCacheTile>>,
}

impl CowTileLayer {
    pub(super) fn get(&self, sheet: SheetId, addr: CellAddr) -> Option<&CachedEvalEntry> {
        let key = TileKey::from_coord(sheet, addr);
        let offset = local_tile_offset(addr);
        self.tiles.get(&key).and_then(|t| t.cells.get(&offset))
    }

    /// Inserts or updates a cell using Copy-on-Write (`Arc::make_mut`).
    /// Returns `(previous_entry, did_clone_shared_tile)`.
    pub(super) fn insert(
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
    pub(super) fn get_mut(
        &mut self,
        sheet: SheetId,
        addr: CellAddr,
    ) -> (Option<&mut CachedEvalEntry>, bool) {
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
    pub(super) fn remove(
        &mut self,
        sheet: SheetId,
        addr: CellAddr,
    ) -> (Option<CachedEvalEntry>, bool) {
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
    pub(super) fn tile_count(&self) -> usize {
        self.tiles.len()
    }
}

/// Captured immutable Copy-on-Write snapshot of the cache state at a specific `Epoch`.
#[derive(Debug, Clone)]
pub struct CowRangeSnapshot {
    pub id: SnapshotId,
    pub epoch: Epoch,
    pub label: String,
    pub(super) layer: CowTileLayer,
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

    pub(super) fn record_delta(&mut self, delta: CellCacheDelta) {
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
pub(super) fn diff_tile_layers(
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

pub(super) fn diff_two_tiles<F>(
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
pub(super) fn cell_values_bitwise_eq(a: &CellValue, b: &CellValue) -> bool {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => x.to_bits() == y.to_bits(),
        _ => a == b,
    }
}
