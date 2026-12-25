//! Hierarchical 64-bit radix bitset trees (`HierBitTree64`), 2D sparse bit matrices,
//! and multi-level Zone-Map summary trees for O(1)/O(log_64 N) spreadsheet grid operations.
//!
//! Covers the full ECMA-376 spreadsheet row domain `1..=1_048_576` (`2^20` rows) in 3 radix-64 levels:
//! - Level 0 (leaf):   64 rows per `u64` word (`16_384` possible leaves, stored sparsely)
//! - Level 1 (mid):    64 leaves = `4_096` rows per `u64` word (`256` words)
//! - Level 2 (top):    64 mid words = `262_144` rows per `u64` word (`4` words)
//! - Level 3 (root):   4 bits in a single `u8` covering all `1_048_576` rows

use std::collections::BTreeMap;

use crate::bitgrid::{CalcError, StripeStats};
use crate::coord::EXCEL_MAX_ROWS;

/// Number of Level-1 summary words (`256 * 4096 = 1_048_576`).
const L1_WORDS: usize = 256;
/// Number of Level-2 summary words (`4 * 262_144 = 1_048_576`).
const L2_WORDS: usize = 4;

/// 3-level 64-way radix bitset over 1-based spreadsheet rows `1..=1_048_576`.
///
/// Supports O(1) membership, O(1) `next_set` / `prev_set` / `first_set` / `last_set`
/// via hardware `TZCNT`/`LZCNT` (`trailing_zeros`/`leading_zeros`), and hardware `POPCNT`
/// (`count_ones`) range counts without scanning empty gaps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HierBitTree64 {
    /// Top-level 4-bit occupancy mask (bit `k` set iff `l2[k] != 0`).
    root: u8,
    /// 4 words, each covering 262,144 rows (bit `j` set iff `l1[k*64 + j] != 0`).
    l2: [u64; L2_WORDS],
    /// 256 words, each covering 4,096 rows (bit `m` set iff leaf `(k*64+j)*64 + m` is non-zero).
    l1: Box<[u64; L1_WORDS]>,
    /// Sparse leaf words keyed by `leaf_idx = (row - 1) >> 6` (`0..16_384`).
    /// Only non-zero leaves are stored.
    leaves: BTreeMap<u16, u64>,
    /// Cached exact cardinality.
    len: u32,
}

impl Default for HierBitTree64 {
    fn default() -> Self {
        Self::new()
    }
}

impl HierBitTree64 {
    /// Creates an empty hierarchical 64-bit bitset.
    pub fn new() -> Self {
        Self {
            root: 0,
            l2: [0u64; L2_WORDS],
            l1: Box::new([0u64; L1_WORDS]),
            leaves: BTreeMap::new(),
            len: 0,
        }
    }

    #[inline]
    fn decompose(row_1based: u32) -> Option<(u16, u8, usize, u8, usize, u8)> {
        if row_1based == 0 || row_1based > EXCEL_MAX_ROWS {
            return None;
        }
        let r0 = row_1based - 1;
        let leaf_idx = (r0 >> 6) as u16;
        let leaf_bit = (r0 & 63) as u8;
        let l1_idx = (leaf_idx >> 6) as usize;
        let l1_bit = (leaf_idx & 63) as u8;
        let l2_idx = l1_idx >> 6;
        let l2_bit = (l1_idx & 63) as u8;
        Some((leaf_idx, leaf_bit, l1_idx, l1_bit, l2_idx, l2_bit))
    }

    /// Returns total number of set rows.
    #[inline]
    pub fn len(&self) -> u32 {
        self.len
    }

    /// Returns true if no rows are set.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.root == 0
    }

    /// Returns number of active 64-row leaf blocks.
    #[inline]
    pub fn leaf_count(&self) -> usize {
        self.leaves.len()
    }

    /// Approximate heap memory footprint in bytes.
    pub fn memory_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + L1_WORDS * std::mem::size_of::<u64>() + self.leaves.len() * 32
    }

    /// Sets 1-based row `row`. Returns `true` if the bit transitioned `0 -> 1`.
    pub fn insert(&mut self, row: u32) -> bool {
        let Some((leaf_idx, leaf_bit, l1_idx, l1_bit, l2_idx, l2_bit)) = Self::decompose(row)
        else {
            return false;
        };
        let mask = 1u64 << leaf_bit;
        let entry = self.leaves.entry(leaf_idx).or_insert(0);
        if (*entry & mask) != 0 {
            return false;
        }
        *entry |= mask;
        self.l1[l1_idx] |= 1u64 << l1_bit;
        self.l2[l2_idx] |= 1u64 << l2_bit;
        self.root |= 1u8 << l2_idx;
        self.len += 1;
        true
    }

    /// Clears 1-based row `row`. Returns `true` if the bit transitioned `1 -> 0`.
    pub fn remove(&mut self, row: u32) -> bool {
        let Some((leaf_idx, leaf_bit, l1_idx, l1_bit, l2_idx, l2_bit)) = Self::decompose(row)
        else {
            return false;
        };
        let mask = 1u64 << leaf_bit;
        let should_drop = match self.leaves.get_mut(&leaf_idx) {
            Some(word) => {
                if (*word & mask) == 0 {
                    return false;
                }
                *word &= !mask;
                *word == 0
            }
            None => return false,
        };
        self.len -= 1;
        if should_drop {
            self.leaves.remove(&leaf_idx);
            self.l1[l1_idx] &= !(1u64 << l1_bit);
            if self.l1[l1_idx] == 0 {
                self.l2[l2_idx] &= !(1u64 << l2_bit);
                if self.l2[l2_idx] == 0 {
                    self.root &= !(1u8 << l2_idx);
                }
            }
        }
        true
    }

    /// Tests whether 1-based row `row` is set in O(1) summary short-circuit.
    #[inline]
    pub fn contains(&self, row: u32) -> bool {
        let Some((leaf_idx, leaf_bit, l1_idx, l1_bit, l2_idx, l2_bit)) = Self::decompose(row)
        else {
            return false;
        };
        if (self.root & (1u8 << l2_idx)) == 0 {
            return false;
        }
        if (self.l2[l2_idx] & (1u64 << l2_bit)) == 0 {
            return false;
        }
        if (self.l1[l1_idx] & (1u64 << l1_bit)) == 0 {
            return false;
        }
        self.leaves
            .get(&leaf_idx)
            .map(|&w| (w & (1u64 << leaf_bit)) != 0)
            .unwrap_or(false)
    }

    /// Sets an entire leaf word directly (fast bulk initialization / bitboard ops).
    pub fn set_leaf_word(&mut self, leaf_idx: u16, word: u64) {
        if leaf_idx >= 16_384 {
            return;
        }
        let old = self.leaves.get(&leaf_idx).copied().unwrap_or(0);
        if old == word {
            return;
        }
        let l1_idx = (leaf_idx >> 6) as usize;
        let l1_bit = (leaf_idx & 63) as u8;
        let l2_idx = l1_idx >> 6;
        let l2_bit = (l1_idx & 63) as u8;

        self.len = self.len - old.count_ones() + word.count_ones();
        if word == 0 {
            self.leaves.remove(&leaf_idx);
            self.l1[l1_idx] &= !(1u64 << l1_bit);
            if self.l1[l1_idx] == 0 {
                self.l2[l2_idx] &= !(1u64 << l2_bit);
                if self.l2[l2_idx] == 0 {
                    self.root &= !(1u8 << l2_idx);
                }
            }
        } else {
            self.leaves.insert(leaf_idx, word);
            self.l1[l1_idx] |= 1u64 << l1_bit;
            self.l2[l2_idx] |= 1u64 << l2_bit;
            self.root |= 1u8 << l2_idx;
        }
    }

    /// Reads the raw 64-row leaf word for `leaf_idx = (row - 1) >> 6`.
    #[inline]
    pub fn leaf_word(&self, leaf_idx: u16) -> u64 {
        self.leaves.get(&leaf_idx).copied().unwrap_or(0)
    }

    /// Returns the smallest set 1-based row in O(1) using TZCNT.
    pub fn first_set(&self) -> Option<u32> {
        if self.root == 0 {
            return None;
        }
        let l2_idx = self.root.trailing_zeros() as usize;
        let l2_bit = self.l2[l2_idx].trailing_zeros() as usize;
        let l1_idx = (l2_idx << 6) | l2_bit;
        let l1_bit = self.l1[l1_idx].trailing_zeros() as usize;
        let leaf_idx = ((l1_idx << 6) | l1_bit) as u16;
        let leaf = *self.leaves.get(&leaf_idx)?;
        let bit = leaf.trailing_zeros();
        Some((((leaf_idx as u32) << 6) | bit) + 1)
    }

    /// Returns the largest set 1-based row in O(1) using LZCNT.
    pub fn last_set(&self) -> Option<u32> {
        if self.root == 0 {
            return None;
        }
        let l2_idx = (7 - self.root.leading_zeros()) as usize;
        let l2_bit = (63 - self.l2[l2_idx].leading_zeros()) as usize;
        let l1_idx = (l2_idx << 6) | l2_bit;
        let l1_bit = (63 - self.l1[l1_idx].leading_zeros()) as usize;
        let leaf_idx = ((l1_idx << 6) | l1_bit) as u16;
        let leaf = *self.leaves.get(&leaf_idx)?;
        let bit = 63 - leaf.leading_zeros();
        Some((((leaf_idx as u32) << 6) | bit) + 1)
    }

    /// Finds the smallest set row `>= start_row` in O(1) worst-case (at most 3 bit-scans).
    pub fn next_set_from(&self, start_row: u32) -> Option<u32> {
        if self.root == 0 || start_row > EXCEL_MAX_ROWS {
            return None;
        }
        let r_start = start_row.max(1);
        let (leaf_idx, leaf_bit, l1_idx, l1_bit, l2_idx, l2_bit) = Self::decompose(r_start)?;

        // 1. Check remaining bits in current leaf
        if (self.l1[l1_idx] & (1u64 << l1_bit)) != 0 {
            if let Some(&leaf) = self.leaves.get(&leaf_idx) {
                let masked = leaf & (!0u64 << leaf_bit);
                if masked != 0 {
                    let b = masked.trailing_zeros();
                    return Some((((leaf_idx as u32) << 6) | b) + 1);
                }
            }
        }

        // 2. Check remaining leaves in current L1 word
        if l1_bit < 63 {
            let masked_l1 = self.l1[l1_idx] & (!0u64 << (l1_bit + 1));
            if masked_l1 != 0 {
                let next_l1_bit = masked_l1.trailing_zeros() as usize;
                let next_leaf = ((l1_idx << 6) | next_l1_bit) as u16;
                if let Some(&w) = self.leaves.get(&next_leaf) {
                    return Some((((next_leaf as u32) << 6) | w.trailing_zeros()) + 1);
                }
            }
        }

        // 3. Check remaining L1 words in current L2 word
        if l2_bit < 63 {
            let masked_l2 = self.l2[l2_idx] & (!0u64 << (l2_bit + 1));
            if masked_l2 != 0 {
                let next_l2_bit = masked_l2.trailing_zeros() as usize;
                let next_l1_idx = (l2_idx << 6) | next_l2_bit;
                let next_l1_bit = self.l1[next_l1_idx].trailing_zeros() as usize;
                let next_leaf = ((next_l1_idx << 6) | next_l1_bit) as u16;
                if let Some(&w) = self.leaves.get(&next_leaf) {
                    return Some((((next_leaf as u32) << 6) | w.trailing_zeros()) + 1);
                }
            }
        }

        // 4. Check remaining L2 blocks in root
        if l2_idx < L2_WORDS - 1 {
            let masked_root = self.root & (!0u8 << (l2_idx + 1));
            if masked_root != 0 {
                let next_l2_idx = masked_root.trailing_zeros() as usize;
                let next_l2_bit = self.l2[next_l2_idx].trailing_zeros() as usize;
                let next_l1_idx = (next_l2_idx << 6) | next_l2_bit;
                let next_l1_bit = self.l1[next_l1_idx].trailing_zeros() as usize;
                let next_leaf = ((next_l1_idx << 6) | next_l1_bit) as u16;
                if let Some(&w) = self.leaves.get(&next_leaf) {
                    return Some((((next_leaf as u32) << 6) | w.trailing_zeros()) + 1);
                }
            }
        }

        None
    }

    /// Finds the largest set row `<= end_row` in O(1) worst-case (at most 3 reverse bit-scans).
    pub fn prev_set_from(&self, end_row: u32) -> Option<u32> {
        if self.root == 0 || end_row == 0 {
            return None;
        }
        let r_end = end_row.min(EXCEL_MAX_ROWS);
        let (leaf_idx, leaf_bit, l1_idx, l1_bit, l2_idx, l2_bit) = Self::decompose(r_end)?;

        // 1. Check current leaf up to leaf_bit
        if (self.l1[l1_idx] & (1u64 << l1_bit)) != 0 {
            if let Some(&leaf) = self.leaves.get(&leaf_idx) {
                let mask = if leaf_bit == 63 {
                    u64::MAX
                } else {
                    (1u64 << (leaf_bit + 1)) - 1
                };
                let masked = leaf & mask;
                if masked != 0 {
                    let b = 63 - masked.leading_zeros();
                    return Some((((leaf_idx as u32) << 6) | b) + 1);
                }
            }
        }

        // 2. Check lower bits in current L1 word
        if l1_bit > 0 {
            let masked_l1 = self.l1[l1_idx] & ((1u64 << l1_bit) - 1);
            if masked_l1 != 0 {
                let prev_l1_bit = (63 - masked_l1.leading_zeros()) as usize;
                let prev_leaf = ((l1_idx << 6) | prev_l1_bit) as u16;
                if let Some(&w) = self.leaves.get(&prev_leaf) {
                    let b = 63 - w.leading_zeros();
                    return Some((((prev_leaf as u32) << 6) | b) + 1);
                }
            }
        }

        // 3. Check lower bits in current L2 word
        if l2_bit > 0 {
            let masked_l2 = self.l2[l2_idx] & ((1u64 << l2_bit) - 1);
            if masked_l2 != 0 {
                let prev_l2_bit = (63 - masked_l2.leading_zeros()) as usize;
                let prev_l1_idx = (l2_idx << 6) | prev_l2_bit;
                let prev_l1_bit = (63 - self.l1[prev_l1_idx].leading_zeros()) as usize;
                let prev_leaf = ((prev_l1_idx << 6) | prev_l1_bit) as u16;
                if let Some(&w) = self.leaves.get(&prev_leaf) {
                    let b = 63 - w.leading_zeros();
                    return Some((((prev_leaf as u32) << 6) | b) + 1);
                }
            }
        }

        // 4. Check lower L2 blocks in root
        if l2_idx > 0 {
            let masked_root = self.root & ((1u8 << l2_idx) - 1);
            if masked_root != 0 {
                let prev_l2_idx = (7 - masked_root.leading_zeros()) as usize;
                let prev_l2_bit = (63 - self.l2[prev_l2_idx].leading_zeros()) as usize;
                let prev_l1_idx = (prev_l2_idx << 6) | prev_l2_bit;
                let prev_l1_bit = (63 - self.l1[prev_l1_idx].leading_zeros()) as usize;
                let prev_leaf = ((prev_l1_idx << 6) | prev_l1_bit) as u16;
                if let Some(&w) = self.leaves.get(&prev_leaf) {
                    let b = 63 - w.leading_zeros();
                    return Some((((prev_leaf as u32) << 6) | b) + 1);
                }
            }
        }

        None
    }

    /// Counts set rows in `[lo_row..=hi_row]` using leaf-word POPCNT (`count_ones()`).
    pub fn count_in_range(&self, lo_row: u32, hi_row: u32) -> u32 {
        if self.root == 0 || lo_row > hi_row || lo_row > EXCEL_MAX_ROWS {
            return 0;
        }
        let lo = lo_row.max(1);
        let hi = hi_row.min(EXCEL_MAX_ROWS);
        let lo_leaf = ((lo - 1) >> 6) as u16;
        let hi_leaf = ((hi - 1) >> 6) as u16;
        let lo_bit = ((lo - 1) & 63) as u8;
        let hi_bit = ((hi - 1) & 63) as u8;

        let mut total = 0u32;
        for (&leaf_idx, &word) in self.leaves.range(lo_leaf..=hi_leaf) {
            let mut w = word;
            if leaf_idx == lo_leaf {
                w &= !0u64 << lo_bit;
            }
            if leaf_idx == hi_leaf && hi_bit < 63 {
                w &= (1u64 << (hi_bit + 1)) - 1;
            }
            total += w.count_ones();
        }
        total
    }

    /// Iterates all set 1-based rows in `[lo_row..=hi_row]` in ascending order using TZCNT.
    pub fn iter_range(&self, lo_row: u32, hi_row: u32) -> HierBitTreeRangeIter<'_> {
        if self.root == 0 || lo_row > hi_row || lo_row > EXCEL_MAX_ROWS {
            return HierBitTreeRangeIter {
                tree: self,
                next_row: None,
                hi_row: 0,
                current_leaf: 0,
                current_word: 0,
            };
        }
        let lo = lo_row.max(1);
        let hi = hi_row.min(EXCEL_MAX_ROWS);
        let first = self.next_set_from(lo).filter(|&r| r <= hi);
        let (cur_leaf, cur_word) = match first {
            Some(r) => {
                let lf = ((r - 1) >> 6) as u16;
                let bit = ((r - 1) & 63) as u8;
                let mut w = self.leaf_word(lf) & (!0u64 << bit);
                let hi_leaf = ((hi - 1) >> 6) as u16;
                let hi_bit = ((hi - 1) & 63) as u8;
                if lf == hi_leaf && hi_bit < 63 {
                    w &= (1u64 << (hi_bit + 1)) - 1;
                }
                (lf, w)
            }
            None => (0, 0),
        };
        HierBitTreeRangeIter {
            tree: self,
            next_row: first,
            hi_row: hi,
            current_leaf: cur_leaf,
            current_word: cur_word,
        }
    }

    /// Bitwise OR (`self |= other`) across leaf words.
    pub fn union_with(&mut self, other: &Self) {
        for (&leaf_idx, &w) in &other.leaves {
            let cur = self.leaf_word(leaf_idx);
            self.set_leaf_word(leaf_idx, cur | w);
        }
    }

    /// Bitwise AND (`self &= other`) across leaf words.
    pub fn intersect_with(&mut self, other: &Self) {
        let keys: Vec<u16> = self.leaves.keys().copied().collect();
        for leaf_idx in keys {
            let cur = self.leaf_word(leaf_idx);
            let rhs = other.leaf_word(leaf_idx);
            self.set_leaf_word(leaf_idx, cur & rhs);
        }
    }

    /// Bitwise difference (`self &= !other`) across leaf words.
    pub fn difference_with(&mut self, other: &Self) {
        for (&leaf_idx, &w) in &other.leaves {
            let cur = self.leaf_word(leaf_idx);
            if (cur & w) != 0 {
                self.set_leaf_word(leaf_idx, cur & !w);
            }
        }
    }

    /// Clears all bits in O(active leaves).
    pub fn clear(&mut self) {
        self.root = 0;
        self.l2 = [0u64; L2_WORDS];
        *self.l1 = [0u64; L1_WORDS];
        self.leaves.clear();
        self.len = 0;
    }
}

/// Hardware-TZCNT iterator over a `[lo..=hi]` range in `HierBitTree64`.
pub struct HierBitTreeRangeIter<'a> {
    tree: &'a HierBitTree64,
    next_row: Option<u32>,
    hi_row: u32,
    current_leaf: u16,
    current_word: u64,
}

impl<'a> Iterator for HierBitTreeRangeIter<'a> {
    type Item = u32;

    #[inline]
    fn next(&mut self) -> Option<u32> {
        if self.current_word != 0 {
            let bit = self.current_word.trailing_zeros();
            self.current_word &= self.current_word - 1;
            let row = (((self.current_leaf as u32) << 6) | bit) + 1;
            if row <= self.hi_row {
                return Some(row);
            }
            self.current_word = 0;
            self.next_row = None;
            return None;
        }
        let start_next = (((self.current_leaf as u32) + 1) << 6) + 1;
        if self.next_row.is_none() || start_next > self.hi_row {
            self.next_row = None;
            return None;
        }
        let next_r = self.tree.next_set_from(start_next)?;
        if next_r > self.hi_row {
            self.next_row = None;
            return None;
        }
        let lf = ((next_r - 1) >> 6) as u16;
        let bit = ((next_r - 1) & 63) as u8;
        let mut w = self.tree.leaf_word(lf) & (!0u64 << bit);
        let hi_leaf = ((self.hi_row - 1) >> 6) as u16;
        let hi_bit = ((self.hi_row - 1) & 63) as u8;
        if lf == hi_leaf && hi_bit < 63 {
            w &= (1u64 << (hi_bit + 1)) - 1;
        }
        self.current_leaf = lf;
        let out_bit = w.trailing_zeros();
        self.current_word = w & (w - 1);
        Some((((lf as u32) << 6) | out_bit) + 1)
    }
}

/// Super-stripe rollup covering 64 stripes (`4,096` rows) for O(N/4096) ultra-wide column scans.
#[derive(Debug, Clone, Copy)]
pub struct SuperStripeStats {
    pub numeric_count: u32,
    pub non_blank_count: u32,
    pub first_error: Option<CalcError>,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
    /// Bitmask of which of the 64 child stripes have been materialized and are clean.
    pub valid_stripe_mask: u64,
}

impl Default for SuperStripeStats {
    fn default() -> Self {
        Self {
            numeric_count: 0,
            non_blank_count: 0,
            first_error: None,
            sum: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            valid_stripe_mask: 0,
        }
    }
}

impl SuperStripeStats {
    /// Combines a child 64-row `StripeStats` into this 4,096-row rollup.
    #[inline]
    pub fn fold_stripe(&mut self, local_idx: u8, s: &StripeStats) {
        self.numeric_count += s.numeric_count as u32;
        self.non_blank_count += s.non_blank_count as u32;
        if self.first_error.is_none() {
            self.first_error = s.first_error;
        }
        if s.numeric_count > 0 {
            self.sum += s.sum;
            if s.min < self.min {
                self.min = s.min;
            }
            if s.max > self.max {
                self.max = s.max;
            }
        }
        self.valid_stripe_mask |= 1u64 << local_idx;
    }

    /// Returns true if the entire 4,096-row super-stripe can be pruned for predicate `x > threshold`.
    #[inline]
    pub fn can_prune_gt(&self, threshold: f64) -> bool {
        self.numeric_count == 0 || self.max <= threshold
    }

    /// Returns true if the entire 4,096-row super-stripe can be pruned for predicate `x >= threshold`.
    #[inline]
    pub fn can_prune_ge(&self, threshold: f64) -> bool {
        self.numeric_count == 0 || self.max < threshold
    }

    /// Returns true if the entire 4,096-row super-stripe can be pruned for predicate `x < threshold`.
    #[inline]
    pub fn can_prune_lt(&self, threshold: f64) -> bool {
        self.numeric_count == 0 || self.min >= threshold
    }

    /// Returns true if the entire 4,096-row super-stripe can be pruned for predicate `x <= threshold`.
    #[inline]
    pub fn can_prune_le(&self, threshold: f64) -> bool {
        self.numeric_count == 0 || self.min > threshold
    }

    /// Returns true if the entire 4,096-row super-stripe can be pruned for equality `x == target`.
    #[inline]
    pub fn can_prune_eq(&self, target: f64) -> bool {
        self.numeric_count == 0 || target < self.min || target > self.max
    }
}

/// Two-tier hierarchical Zone-Map (64-row stripes + 4,096-row super-stripes) with bitset dirty tracking.
#[derive(Debug, Clone, Default)]
pub struct HierColZoneMap {
    stripes: BTreeMap<u32, StripeStats>,
    super_stripes: BTreeMap<u16, SuperStripeStats>,
    /// Dirty 64-row stripe indices stored in a compact bitset keyed by super-stripe `u16`.
    dirty_stripe_masks: BTreeMap<u16, u64>,
}

impl HierColZoneMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks 64-row `stripe_idx` dirty in O(1) bit operation and invalidates its parent super-stripe.
    #[inline]
    pub fn mark_stripe_dirty(&mut self, stripe_idx: u32) {
        let super_id = (stripe_idx >> 6) as u16;
        let bit = (stripe_idx & 63) as u8;
        *self.dirty_stripe_masks.entry(super_id).or_insert(0) |= 1u64 << bit;
        self.super_stripes.remove(&super_id);
    }

    #[inline]
    pub fn is_stripe_dirty(&self, stripe_idx: u32) -> bool {
        let super_id = (stripe_idx >> 6) as u16;
        let bit = (stripe_idx & 63) as u8;
        self.dirty_stripe_masks
            .get(&super_id)
            .map(|&m| (m & (1u64 << bit)) != 0)
            .unwrap_or(false)
    }

    /// Stores freshly computed stats for `stripe_idx` and clears its dirty bit.
    pub fn update_stripe(&mut self, stripe_idx: u32, stats: StripeStats) {
        let super_id = (stripe_idx >> 6) as u16;
        let bit = (stripe_idx & 63) as u8;
        self.stripes.insert(stripe_idx, stats);
        if let Some(mask) = self.dirty_stripe_masks.get_mut(&super_id) {
            *mask &= !(1u64 << bit);
            if *mask == 0 {
                self.dirty_stripe_masks.remove(&super_id);
            }
        }
        self.super_stripes.remove(&super_id);
    }

    /// Reads a clean cached 64-row stripe if available.
    #[inline]
    pub fn peek_clean_stripe(&self, stripe_idx: u32) -> Option<StripeStats> {
        if self.is_stripe_dirty(stripe_idx) {
            return None;
        }
        self.stripes.get(&stripe_idx).copied()
    }

    /// Builds or retrieves the 4,096-row super-stripe rollup if all 64 child stripes are clean.
    pub fn get_or_build_super_stripe(&mut self, super_id: u16) -> Option<SuperStripeStats> {
        if self.dirty_stripe_masks.contains_key(&super_id) {
            return None;
        }
        if let Some(&cached) = self.super_stripes.get(&super_id) {
            return Some(cached);
        }
        let base_stripe = (super_id as u32) << 6;
        let mut agg = SuperStripeStats::default();
        for offset in 0..64u32 {
            let s = self.stripes.get(&(base_stripe + offset))?;
            agg.fold_stripe(offset as u8, s);
        }
        self.super_stripes.insert(super_id, agg);
        Some(agg)
    }

    /// Returns number of dirty 64-row stripes tracked across this column.
    pub fn dirty_stripe_count(&self) -> u32 {
        self.dirty_stripe_masks
            .values()
            .map(|m| m.count_ones())
            .sum()
    }
}

/// Column-partitioned 2D bitset matrix mapping `col -> HierBitTree64` for fast sparse column scans
/// (e.g., `A:A` extent bounding, hidden-row masking, formula-cell indexing, and dirty propagation).
#[derive(Debug, Clone, Default)]
pub struct SparseColBitMatrix {
    cols: BTreeMap<u16, HierBitTree64>,
}

impl SparseColBitMatrix {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, row: u32, col: u16) -> bool {
        self.cols.entry(col).or_default().insert(row)
    }

    pub fn remove(&mut self, row: u32, col: u16) -> bool {
        let mut drop_col = false;
        let changed = if let Some(tree) = self.cols.get_mut(&col) {
            let c = tree.remove(row);
            drop_col = tree.is_empty();
            c
        } else {
            false
        };
        if drop_col {
            self.cols.remove(&col);
        }
        changed
    }

    #[inline]
    pub fn contains(&self, row: u32, col: u16) -> bool {
        self.cols
            .get(&col)
            .map(|t| t.contains(row))
            .unwrap_or(false)
    }

    /// Returns tightest populated `(min_row, max_row)` bounds for a single column in O(1).
    pub fn col_row_bounds(&self, col: u16) -> Option<(u32, u32)> {
        let tree = self.cols.get(&col)?;
        Some((tree.first_set()?, tree.last_set()?))
    }

    /// Returns exact populated cell count inside `[r1..=r2, c1..=c2]` using POPCNT.
    pub fn count_in_rect(&self, r1: u32, c1: u16, r2: u32, c2: u16) -> u32 {
        let (lo_r, hi_r) = (r1.min(r2), r1.max(r2));
        let (lo_c, hi_c) = (c1.min(c2), c1.max(c2));
        let mut total = 0u32;
        for (_, tree) in self.cols.range(lo_c..=hi_c) {
            total += tree.count_in_range(lo_r, hi_r);
        }
        total
    }

    /// Accesses the underlying hierarchical row bitset for column `col`.
    #[inline]
    pub fn column_tree(&self, col: u16) -> Option<&HierBitTree64> {
        self.cols.get(&col)
    }

    /// Total set cells across all columns.
    pub fn total_set(&self) -> u64 {
        self.cols.values().map(|t| t.len() as u64).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hier_bit_tree_full_excel_row_domain_and_navigation() {
        let mut tree = HierBitTree64::new();
        let rows = [
            1, 2, 64, 65, 4096, 4097, 262_144, 262_145, 500_000, 1_048_576,
        ];
        for &r in &rows {
            assert!(tree.insert(r));
            assert!(!tree.insert(r));
        }
        assert_eq!(tree.len(), rows.len() as u32);
        assert_eq!(tree.first_set(), Some(1));
        assert_eq!(tree.last_set(), Some(1_048_576));
        assert_eq!(tree.next_set_from(3), Some(64));
        assert_eq!(tree.next_set_from(65), Some(65));
        assert_eq!(tree.next_set_from(66), Some(4096));
        assert_eq!(tree.next_set_from(262_146), Some(500_000));
        assert_eq!(tree.prev_set_from(500_000), Some(500_000));
        assert_eq!(tree.prev_set_from(499_999), Some(262_145));
        assert_eq!(tree.prev_set_from(63), Some(2));
        assert_eq!(tree.count_in_range(64, 500_000), 7);

        let collected: Vec<u32> = tree.iter_range(1, 1_048_576).collect();
        assert_eq!(collected, rows);

        assert!(tree.remove(1));
        assert!(tree.remove(1_048_576));
        assert_eq!(tree.first_set(), Some(2));
        assert_eq!(tree.last_set(), Some(500_000));
    }

    #[test]
    fn hier_bit_tree_set_algebra_and_zone_rollups() {
        let mut a = HierBitTree64::new();
        let mut b = HierBitTree64::new();
        for r in [10, 70, 5000, 300_000] {
            a.insert(r);
        }
        for r in [70, 5000, 900_000] {
            b.insert(r);
        }
        let mut inter = a.clone();
        inter.intersect_with(&b);
        assert_eq!(
            inter.iter_range(1, EXCEL_MAX_ROWS).collect::<Vec<_>>(),
            vec![70, 5000]
        );

        let mut uni = a.clone();
        uni.union_with(&b);
        assert_eq!(
            uni.iter_range(1, EXCEL_MAX_ROWS).collect::<Vec<_>>(),
            vec![10, 70, 5000, 300_000, 900_000]
        );

        let mut diff = a.clone();
        diff.difference_with(&b);
        assert_eq!(
            diff.iter_range(1, EXCEL_MAX_ROWS).collect::<Vec<_>>(),
            vec![10, 300_000]
        );

        let mut zm = HierColZoneMap::new();
        for s in 0..64u32 {
            zm.update_stripe(
                s,
                StripeStats {
                    numeric_count: 10,
                    non_blank_count: 10,
                    first_error: None,
                    sum: 100.0,
                    min: 5.0,
                    max: 20.0,
                },
            );
        }
        let sup = zm.get_or_build_super_stripe(0).expect("super stripe clean");
        assert_eq!(sup.numeric_count, 640);
        assert_eq!(sup.sum, 6400.0);
        assert!(sup.can_prune_gt(20.0));
        assert!(sup.can_prune_lt(5.0));
        assert!(!sup.can_prune_eq(12.0));
        zm.mark_stripe_dirty(17);
        assert_eq!(zm.dirty_stripe_count(), 1);
        assert!(zm.get_or_build_super_stripe(0).is_none());
    }
}
