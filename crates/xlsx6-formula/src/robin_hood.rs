//! Cache-friendly open-addressed Robin-Hood hash index and sorted binary-search index
//! for O(1) exact and O(log N) approximate spreadsheet lookups (`XLOOKUP`, `VLOOKUP`,
//! `HLOOKUP`, `XMATCH`, `MATCH`).
//!
//! Design highlights:
//! - Contiguous power-of-two slot table (`load factor <= 0.72`) for L1/L2 cache locality.
//! - SplitMix64/WyHash-inspired 64-bit hash mixing with 15-bit fingerprint tags in each slot
//!   to reject non-matching keys without touching heap `String` payloads.
//! - Robin-Hood probe-distance (PSL) balancing keeping maximum probe lengths tight (typically <= 4).
//! - Simultaneous `first_row` (search_mode = +1) and `last_row` (search_mode = -1) tracking.
//! - Optional sorted numeric/text secondary index for binary-search approximate matching
//!   (`match_mode = -1` exact-or-next-smaller, `match_mode = +1` exact-or-next-larger).

use xlsx6_grid::{CellAddr, CellValue, SparseSheet};

use crate::optimizer::LookupKey;

const MAX_LOAD_NUM: usize = 72;
const MAX_LOAD_DEN: usize = 100;

/// Fast 64-bit SplitMix64 finalizer for uniform bit dispersion without external crates.
#[inline]
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Computes a 64-bit hash for `LookupKey` using FNV-1a + SplitMix64 finalization.
#[inline]
pub fn hash_lookup_key(key: &LookupKey) -> u64 {
    match key {
        LookupKey::NumBits(bits) => mix64(*bits ^ 0x9E37_79B9_7F4A_7C15),
        LookupKey::Bool(b) => mix64(if *b {
            0xA5A5_5A5A_1111_2222
        } else {
            0x5A5A_A5A5_3333_4444
        }),
        LookupKey::TextLower(s) => {
            let mut h = 0xCBF2_9CE4_8422_2325u64;
            for &byte in s.as_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01B3);
            }
            mix64(h ^ (s.len() as u64))
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RobinHoodSlot {
    /// `0` means empty; non-zero stores `(psl + 1)` in low 16 bits and 15-bit hash tag in upper bits.
    meta: u32,
    key: Option<LookupKey>,
    first_pos: u32,
    last_pos: u32,
}

impl RobinHoodSlot {
    #[inline]
    fn is_empty(&self) -> bool {
        self.meta == 0
    }

    #[inline]
    fn pack_meta(psl: u16, tag15: u16) -> u32 {
        (((tag15 as u32) & 0x7FFF) << 17) | ((psl as u32) + 1)
    }

    #[inline]
    fn psl(&self) -> u16 {
        ((self.meta & 0x1_FFFF).saturating_sub(1)) as u16
    }

    #[inline]
    fn tag15(&self) -> u16 {
        ((self.meta >> 17) & 0x7FFF) as u16
    }
}

/// Statistics collected on a `RobinHoodLookupIndex` for telemetry and cost-model calibration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RobinHoodStats {
    pub entries: usize,
    pub capacity: usize,
    pub max_psl: u16,
    pub total_probes: u64,
    pub total_hits: u64,
    pub memory_bytes: usize,
}

/// Open-addressed Robin-Hood lookup index supporting O(1) first/last exact probes
/// and O(log N) binary-search approximate matches.
#[derive(Debug, Clone)]
pub struct RobinHoodLookupIndex {
    slots: Vec<RobinHoodSlot>,
    mask: usize,
    len: usize,
    max_psl: u16,
    probes: u64,
    hits: u64,
    /// Optional sorted numeric `(value, first_row)` entries for approximate matches (`match_mode = ±1`).
    sorted_nums: Vec<(f64, u32)>,
    /// Optional sorted lowercase text `(text, first_row)` entries for approximate matches.
    sorted_texts: Vec<(String, u32)>,
    /// Whether the underlying range was observed to be non-decreasing.
    is_monotone_asc: bool,
}

impl RobinHoodLookupIndex {
    /// Creates a new Robin-Hood index sized for `expected_entries`.
    pub fn with_capacity(expected_entries: usize) -> Self {
        let min_cap = ((expected_entries.saturating_mul(MAX_LOAD_DEN)) / MAX_LOAD_NUM + 1)
            .max(16)
            .next_power_of_two();
        Self {
            slots: vec![RobinHoodSlot::default(); min_cap],
            mask: min_cap - 1,
            len: 0,
            max_psl: 0,
            probes: 0,
            hits: 0,
            sorted_nums: Vec::new(),
            sorted_texts: Vec::new(),
            is_monotone_asc: true,
        }
    }

    /// Builds a Robin-Hood index directly over a sparse worksheet column range `[r1..=r2]`.
    pub fn build_from_sheet_col(sheet: &SparseSheet, col: u16, r1: u32, r2: u32) -> Self {
        let (lo_r, hi_r) = (r1.min(r2), r1.max(r2));
        let populated = sheet.iter_populated_in_rect(lo_r, col, hi_r, col);
        let mut idx = Self::with_capacity(populated.len());
        let mut prev_num: Option<f64> = None;

        for (addr, cell) in populated {
            if let Some(key) = LookupKey::from_cell_value(&cell.value) {
                match &cell.value {
                    CellValue::Number(n) if n.is_finite() => {
                        let norm = if *n == 0.0 { 0.0 } else { *n };
                        if let Some(p) = prev_num {
                            if norm < p {
                                idx.is_monotone_asc = false;
                            }
                        }
                        prev_num = Some(norm);
                        idx.sorted_nums.push((norm, addr.row));
                    }
                    CellValue::Text(s) => {
                        idx.sorted_texts.push((s.to_lowercase(), addr.row));
                    }
                    _ => {}
                }
                idx.insert(key, addr.row);
            }
        }
        idx.finalize_sorted_aux();
        idx
    }

    /// Builds a Robin-Hood index directly over a sparse worksheet row range `[c1..=c2]` (for `HLOOKUP` / horizontal `XLOOKUP`).
    pub fn build_from_sheet_row(sheet: &SparseSheet, row: u32, c1: u16, c2: u16) -> Self {
        let (lo_c, hi_c) = (c1.min(c2), c1.max(c2));
        let populated = sheet.iter_populated_in_rect(row, lo_c, row, hi_c);
        let mut idx = Self::with_capacity(populated.len());
        for (addr, cell) in populated {
            if let Some(key) = LookupKey::from_cell_value(&cell.value) {
                if let CellValue::Number(n) = cell.value {
                    if n.is_finite() {
                        idx.sorted_nums
                            .push((if n == 0.0 { 0.0 } else { n }, addr.col as u32));
                    }
                }
                idx.insert(key, addr.col as u32);
            }
        }
        idx.finalize_sorted_aux();
        idx
    }

    fn finalize_sorted_aux(&mut self) {
        self.sorted_nums
            .sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        self.sorted_texts
            .sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }

    /// Inserts `(key, pos)` preserving both earliest (`first_pos`) and latest (`last_pos`) occurrence.
    pub fn insert(&mut self, key: LookupKey, pos: u32) {
        if (self.len + 1) * MAX_LOAD_DEN > self.slots.len() * MAX_LOAD_NUM {
            self.grow();
        }
        let h = hash_lookup_key(&key);
        let tag15 = ((h >> 49) & 0x7FFF) as u16;
        let mut slot_idx = (h as usize) & self.mask;
        let mut cur_psl: u16 = 0;
        let mut cur_key = key;
        let mut cur_first = pos;
        let mut cur_last = pos;
        let mut cur_tag = tag15;

        loop {
            let slot = &mut self.slots[slot_idx];
            if slot.is_empty() {
                slot.meta = RobinHoodSlot::pack_meta(cur_psl, cur_tag);
                slot.key = Some(cur_key);
                slot.first_pos = cur_first;
                slot.last_pos = cur_last;
                self.len += 1;
                if cur_psl > self.max_psl {
                    self.max_psl = cur_psl;
                }
                return;
            }
            if slot.tag15() == cur_tag && slot.key.as_ref() == Some(&cur_key) {
                if cur_first < slot.first_pos {
                    slot.first_pos = cur_first;
                }
                if cur_last > slot.last_pos {
                    slot.last_pos = cur_last;
                }
                return;
            }
            let existing_psl = slot.psl();
            if existing_psl < cur_psl {
                // Robin-Hood steal: displace closer-to-home slot forward.
                let old_tag = slot.tag15();
                let old_first = slot.first_pos;
                let old_last = slot.last_pos;
                let old_key = slot.key.replace(cur_key);
                slot.meta = RobinHoodSlot::pack_meta(cur_psl, cur_tag);
                slot.first_pos = cur_first;
                slot.last_pos = cur_last;
                if cur_psl > self.max_psl {
                    self.max_psl = cur_psl;
                }
                if let Some(k) = old_key {
                    cur_key = k;
                } else {
                    return;
                }
                cur_tag = old_tag;
                cur_first = old_first;
                cur_last = old_last;
                cur_psl = existing_psl;
            }
            cur_psl = cur_psl.saturating_add(1);
            slot_idx = (slot_idx + 1) & self.mask;
        }
    }

    fn grow(&mut self) {
        let new_cap = (self.slots.len() * 2).max(16);
        let old_slots = std::mem::replace(&mut self.slots, vec![RobinHoodSlot::default(); new_cap]);
        self.mask = new_cap - 1;
        self.len = 0;
        self.max_psl = 0;

        for slot in old_slots {
            if let Some(k) = slot.key {
                self.insert_pair(k, slot.first_pos, slot.last_pos);
            }
        }
    }

    fn insert_pair(&mut self, key: LookupKey, first_pos: u32, last_pos: u32) {
        self.insert(key.clone(), first_pos);
        if last_pos != first_pos {
            self.insert(key, last_pos);
        }
    }

    /// Probes for an exact match, returning `(first_pos, last_pos)` in O(1) expected time.
    #[inline]
    pub fn probe_pair(&mut self, key: &LookupKey) -> Option<(u32, u32)> {
        if self.len == 0 {
            return None;
        }
        self.probes += 1;
        let h = hash_lookup_key(key);
        let tag15 = ((h >> 49) & 0x7FFF) as u16;
        let mut slot_idx = (h as usize) & self.mask;
        let mut psl: u16 = 0;

        loop {
            let slot = &self.slots[slot_idx];
            if slot.is_empty() || slot.psl() < psl {
                return None;
            }
            if slot.tag15() == tag15 && slot.key.as_ref() == Some(key) {
                self.hits += 1;
                return Some((slot.first_pos, slot.last_pos));
            }
            psl = psl.saturating_add(1);
            slot_idx = (slot_idx + 1) & self.mask;
        }
    }

    /// Immutable O(1) exact probe returning the earliest matching position (`search_mode = +1`).
    #[inline]
    pub fn get_first(&self, key: &LookupKey) -> Option<u32> {
        self.probe_const(key).map(|(first, _)| first)
    }

    /// Immutable O(1) exact probe returning the latest matching position (`search_mode = -1`).
    #[inline]
    pub fn get_last(&self, key: &LookupKey) -> Option<u32> {
        self.probe_const(key).map(|(_, last)| last)
    }

    #[inline]
    fn probe_const(&self, key: &LookupKey) -> Option<(u32, u32)> {
        if self.len == 0 {
            return None;
        }
        let h = hash_lookup_key(key);
        let tag15 = ((h >> 49) & 0x7FFF) as u16;
        let mut slot_idx = (h as usize) & self.mask;
        let mut psl: u16 = 0;

        loop {
            let slot = &self.slots[slot_idx];
            if slot.is_empty() || slot.psl() < psl {
                return None;
            }
            if slot.tag15() == tag15 && slot.key.as_ref() == Some(key) {
                return Some((slot.first_pos, slot.last_pos));
            }
            psl = psl.saturating_add(1);
            slot_idx = (slot_idx + 1) & self.mask;
        }
    }

    /// O(log N) approximate lookup for `XLOOKUP` `match_mode = -1` (exact or next smaller item).
    pub fn lookup_exact_or_next_smaller_num(&self, target: f64) -> Option<u32> {
        if self.sorted_nums.is_empty() || !target.is_finite() {
            return None;
        }
        let norm = if target == 0.0 { 0.0 } else { target };
        let pos = self.sorted_nums.partition_point(|&(v, _)| v <= norm);
        if pos == 0 {
            return None;
        }
        let best_val = self.sorted_nums[pos - 1].0;
        // Return earliest row among ties with `best_val`
        let first_idx = self.sorted_nums.partition_point(|&(v, _)| v < best_val);
        Some(self.sorted_nums[first_idx].1)
    }

    /// O(log N) approximate lookup for `XLOOKUP` `match_mode = +1` (exact or next larger item).
    pub fn lookup_exact_or_next_larger_num(&self, target: f64) -> Option<u32> {
        if self.sorted_nums.is_empty() || !target.is_finite() {
            return None;
        }
        let norm = if target == 0.0 { 0.0 } else { target };
        let pos = self.sorted_nums.partition_point(|&(v, _)| v < norm);
        self.sorted_nums.get(pos).map(|&(_, row)| row)
    }

    /// Approximate heap memory footprint in bytes (used by `CostModel` memory-budget decisions).
    pub fn memory_bytes(&self) -> usize {
        let slots_bytes = self.slots.len() * std::mem::size_of::<RobinHoodSlot>();
        let nums_bytes = self.sorted_nums.len() * std::mem::size_of::<(f64, u32)>();
        let text_bytes: usize = self
            .sorted_texts
            .iter()
            .map(|(s, _)| s.capacity() + std::mem::size_of::<(String, u32)>())
            .sum();
        slots_bytes + nums_bytes + text_bytes
    }

    pub fn stats(&self) -> RobinHoodStats {
        RobinHoodStats {
            entries: self.len,
            capacity: self.slots.len(),
            max_psl: self.max_psl,
            total_probes: self.probes,
            total_hits: self.hits,
            memory_bytes: self.memory_bytes(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn is_monotone_asc(&self) -> bool {
        self.is_monotone_asc
    }

    /// Convenience helper for verifying a row value exists in the sheet at the indexed row.
    pub fn verify_sheet_hit(
        &self,
        sheet: &SparseSheet,
        col: u16,
        key: &LookupKey,
    ) -> Option<CellAddr> {
        let row = self.get_first(key)?;
        let addr = CellAddr { row, col };
        let v = sheet.get_value(addr);
        if LookupKey::from_cell_value(&v).as_ref() == Some(key) {
            Some(addr)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xlsx6_grid::{StoredCell, StyleId};

    #[test]
    fn robin_hood_exact_first_last_and_approx_matches() {
        let mut sheet = SparseSheet::new("Prices");
        for i in 1..=2_000u32 {
            let val = if i == 1500 { 100.0 } else { (i as f64) * 10.0 };
            sheet.set_cell(
                CellAddr { row: i, col: 1 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(val),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        let mut idx = RobinHoodLookupIndex::build_from_sheet_col(&sheet, 1, 1, 2_000);
        assert_eq!(idx.len(), 1_999);
        assert!(
            idx.stats().max_psl <= 10,
            "PSL too high: {}",
            idx.stats().max_psl
        );

        let k100 = LookupKey::from_cell_value(&CellValue::Number(100.0)).unwrap();
        assert_eq!(idx.probe_pair(&k100), Some((10, 1500)));
        assert_eq!(idx.get_first(&k100), Some(10));
        assert_eq!(idx.get_last(&k100), Some(1500));

        // Approximate match_mode = -1 (exact or next smaller) and +1 (exact or next larger)
        assert_eq!(idx.lookup_exact_or_next_smaller_num(255.0), Some(25));
        assert_eq!(idx.lookup_exact_or_next_larger_num(255.0), Some(26));
        assert_eq!(idx.lookup_exact_or_next_smaller_num(5.0), None);
        assert_eq!(idx.lookup_exact_or_next_larger_num(5.0), Some(1));
    }
}
