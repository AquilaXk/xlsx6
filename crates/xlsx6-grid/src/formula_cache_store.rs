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

mod cow_snapshot;
mod spill;
#[cfg(test)]
mod tests;

#[cfg(test)]
use cow_snapshot::COW_TILE_ROWS;
use cow_snapshot::{addr_from_tile_offset, diff_tile_layers, CowTileLayer};
pub use cow_snapshot::{CellCacheDelta, CowRangeSnapshot, RangeDiffReport, SnapshotId};
pub use spill::{SpillConflictKind, SpillConflictReport, SpillFootprint, SpillFootprintIndex};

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
