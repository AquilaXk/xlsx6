//! 2D Spatial R-Tree & Interval Index (`RectSpatialIndex`) for O(log N) worksheet region queries
//! (merged cells, conditional formatting Sqref blocks, structured tables, hyperlinks, AutoFilters,
//! comments, and floating drawings/charts) plus O(log N) structural row/column shift displacement.
//!
//! Replaces linear `O(M)` scans over `sheet.merges`, `sheet.conditional_formats`, and `tables`
//! on large workbooks with thousands of merged spans or formatting blocks.
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use crate::coord::{CellAddr, CellRect, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

const MAX_NODE_ENTRIES: usize = 12;
const MIN_NODE_ENTRIES: usize = 4;

/// A 2D bounding box tagged with a user payload ID (`u32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpatialEntry<T: Copy> {
    pub rect: CellRect,
    pub payload: T,
}

#[derive(Debug, Clone)]
enum NodeKind<T: Copy> {
    Leaf(Vec<SpatialEntry<T>>),
    Internal(Vec<RTreeNode<T>>),
}

#[derive(Debug, Clone)]
struct RTreeNode<T: Copy> {
    mbr: CellRect,
    kind: NodeKind<T>,
}

impl<T: Copy> RTreeNode<T> {
    fn new_leaf() -> Self {
        Self {
            mbr: CellRect {
                min_row: 1,
                min_col: 1,
                max_row: 1,
                max_col: 1,
            },
            kind: NodeKind::Leaf(Vec::with_capacity(MAX_NODE_ENTRIES + 1)),
        }
    }

    fn recompute_mbr(&mut self) {
        match &self.kind {
            NodeKind::Leaf(items) => {
                if let Some(first) = items.first() {
                    let mut m = first.rect;
                    for it in &items[1..] {
                        m = union_rect(m, it.rect);
                    }
                    self.mbr = m;
                }
            }
            NodeKind::Internal(children) => {
                if let Some(first) = children.first() {
                    let mut m = first.mbr;
                    for ch in &children[1..] {
                        m = union_rect(m, ch.mbr);
                    }
                    self.mbr = m;
                }
            }
        }
    }

    fn query_point(&self, addr: CellAddr, out: &mut Vec<SpatialEntry<T>>) {
        if !self.mbr.contains(addr) {
            return;
        }
        match &self.kind {
            NodeKind::Leaf(items) => {
                for &it in items {
                    if it.rect.contains(addr) {
                        out.push(it);
                    }
                }
            }
            NodeKind::Internal(children) => {
                for ch in children {
                    ch.query_point(addr, out);
                }
            }
        }
    }

    fn query_intersects(&self, target: CellRect, out: &mut Vec<SpatialEntry<T>>) {
        if !self.mbr.intersects(target) {
            return;
        }
        match &self.kind {
            NodeKind::Leaf(items) => {
                for &it in items {
                    if it.rect.intersects(target) {
                        out.push(it);
                    }
                }
            }
            NodeKind::Internal(children) => {
                for ch in children {
                    ch.query_intersects(target, out);
                }
            }
        }
    }

    fn query_contained_by(&self, container: CellRect, out: &mut Vec<SpatialEntry<T>>) {
        if !self.mbr.intersects(container) {
            return;
        }
        match &self.kind {
            NodeKind::Leaf(items) => {
                for &it in items {
                    if rect_contains_rect(container, it.rect) {
                        out.push(it);
                    }
                }
            }
            NodeKind::Internal(children) => {
                for ch in children {
                    ch.query_contained_by(container, out);
                }
            }
        }
    }

    fn insert(&mut self, entry: SpatialEntry<T>) -> Option<RTreeNode<T>> {
        let needs_split = match &mut self.kind {
            NodeKind::Leaf(items) => {
                items.push(entry);
                items.len() > MAX_NODE_ENTRIES
            }
            NodeKind::Internal(children) => {
                // Choose child requiring minimal MBR area enlargement (tie-break: smallest area)
                let mut best_idx = 0usize;
                let mut best_enlargement = u128::MAX;
                let mut best_area = u128::MAX;
                for (i, ch) in children.iter().enumerate() {
                    let cur_a = rect_area(ch.mbr);
                    let enl = rect_area(union_rect(ch.mbr, entry.rect)).saturating_sub(cur_a);
                    if enl < best_enlargement || (enl == best_enlargement && cur_a < best_area) {
                        best_enlargement = enl;
                        best_area = cur_a;
                        best_idx = i;
                    }
                }
                let maybe_split = children[best_idx].insert(entry);
                if let Some(new_sibling) = maybe_split {
                    children.push(new_sibling);
                }
                children.len() > MAX_NODE_ENTRIES
            }
        };
        self.recompute_mbr();
        if needs_split {
            match &self.kind {
                NodeKind::Leaf(_) => Some(self.split_leaf()),
                NodeKind::Internal(_) => Some(self.split_internal()),
            }
        } else {
            None
        }
    }

    /// Quadratic-seed R-tree leaf split maximizing dead-space separation along row/col axes.
    fn split_leaf(&mut self) -> RTreeNode<T> {
        let items = match &mut self.kind {
            NodeKind::Leaf(v) => std::mem::take(v),
            NodeKind::Internal(_) => return RTreeNode::new_leaf(),
        };
        let (seed_a, seed_b) = pick_quadratic_seeds(&items, |e| e.rect);
        let mut group_a = Vec::with_capacity(MAX_NODE_ENTRIES);
        let mut group_b = Vec::with_capacity(MAX_NODE_ENTRIES);
        let mut mbr_a = items[seed_a].rect;
        let mut mbr_b = items[seed_b].rect;
        group_a.push(items[seed_a]);
        group_b.push(items[seed_b]);

        let mut remaining: Vec<SpatialEntry<T>> = items
            .into_iter()
            .enumerate()
            .filter_map(|(i, e)| {
                if i != seed_a && i != seed_b {
                    Some(e)
                } else {
                    None
                }
            })
            .collect();

        while let Some(entry) = remaining.pop() {
            let rem_len = remaining.len() + 1;
            if group_a.len() + rem_len <= MIN_NODE_ENTRIES {
                mbr_a = union_rect(mbr_a, entry.rect);
                group_a.push(entry);
                continue;
            }
            if group_b.len() + rem_len <= MIN_NODE_ENTRIES {
                mbr_b = union_rect(mbr_b, entry.rect);
                group_b.push(entry);
                continue;
            }
            let enl_a = rect_area(union_rect(mbr_a, entry.rect)).saturating_sub(rect_area(mbr_a));
            let enl_b = rect_area(union_rect(mbr_b, entry.rect)).saturating_sub(rect_area(mbr_b));
            if enl_a < enl_b || (enl_a == enl_b && rect_area(mbr_a) <= rect_area(mbr_b)) {
                mbr_a = union_rect(mbr_a, entry.rect);
                group_a.push(entry);
            } else {
                mbr_b = union_rect(mbr_b, entry.rect);
                group_b.push(entry);
            }
        }

        self.kind = NodeKind::Leaf(group_a);
        self.mbr = mbr_a;
        RTreeNode {
            mbr: mbr_b,
            kind: NodeKind::Leaf(group_b),
        }
    }

    fn split_internal(&mut self) -> RTreeNode<T> {
        let mut children = match &mut self.kind {
            NodeKind::Internal(v) => std::mem::take(v),
            NodeKind::Leaf(_) => return RTreeNode::new_leaf(),
        };
        let (seed_a, seed_b) = pick_quadratic_seeds(&children, |n| n.mbr);
        let (hi, lo) = if seed_a > seed_b {
            (seed_a, seed_b)
        } else {
            (seed_b, seed_a)
        };
        let node_hi = children.remove(hi);
        let node_lo = children.remove(lo);
        let mut group_a = vec![node_lo];
        let mut group_b = vec![node_hi];
        let mut mbr_a = group_a[0].mbr;
        let mut mbr_b = group_b[0].mbr;

        while let Some(ch) = children.pop() {
            let rem_len = children.len() + 1;
            if group_a.len() + rem_len <= MIN_NODE_ENTRIES {
                mbr_a = union_rect(mbr_a, ch.mbr);
                group_a.push(ch);
                continue;
            }
            if group_b.len() + rem_len <= MIN_NODE_ENTRIES {
                mbr_b = union_rect(mbr_b, ch.mbr);
                group_b.push(ch);
                continue;
            }
            let enl_a = rect_area(union_rect(mbr_a, ch.mbr)).saturating_sub(rect_area(mbr_a));
            let enl_b = rect_area(union_rect(mbr_b, ch.mbr)).saturating_sub(rect_area(mbr_b));
            if enl_a < enl_b || (enl_a == enl_b && rect_area(mbr_a) <= rect_area(mbr_b)) {
                mbr_a = union_rect(mbr_a, ch.mbr);
                group_a.push(ch);
            } else {
                mbr_b = union_rect(mbr_b, ch.mbr);
                group_b.push(ch);
            }
        }

        self.kind = NodeKind::Internal(group_a);
        self.mbr = mbr_a;
        RTreeNode {
            mbr: mbr_b,
            kind: NodeKind::Internal(group_b),
        }
    }

    fn collect_all(&self, out: &mut Vec<SpatialEntry<T>>) {
        match &self.kind {
            NodeKind::Leaf(items) => out.extend_from_slice(items),
            NodeKind::Internal(children) => {
                for ch in children {
                    ch.collect_all(out);
                }
            }
        }
    }

    fn height(&self) -> usize {
        match &self.kind {
            NodeKind::Leaf(_) => 1,
            NodeKind::Internal(children) => 1 + children.first().map(|c| c.height()).unwrap_or(0),
        }
    }
}

#[inline]
pub fn union_rect(a: CellRect, b: CellRect) -> CellRect {
    CellRect {
        min_row: a.min_row.min(b.min_row),
        min_col: a.min_col.min(b.min_col),
        max_row: a.max_row.max(b.max_row),
        max_col: a.max_col.max(b.max_col),
    }
}

#[inline]
pub fn rect_area(r: CellRect) -> u128 {
    let h = (r.max_row.saturating_sub(r.min_row) as u128) + 1;
    let w = (r.max_col.saturating_sub(r.min_col) as u128) + 1;
    h.saturating_mul(w)
}

#[inline]
pub fn rect_contains_rect(outer: CellRect, inner: CellRect) -> bool {
    inner.min_row >= outer.min_row
        && inner.max_row <= outer.max_row
        && inner.min_col >= outer.min_col
        && inner.max_col <= outer.max_col
}

#[inline]
pub fn intersect_rect(a: CellRect, b: CellRect) -> Option<CellRect> {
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

fn pick_quadratic_seeds<E>(items: &[E], get_rect: impl Fn(&E) -> CellRect) -> (usize, usize) {
    let n = items.len();
    let mut best_waste = 0u128;
    let mut best_pair = (0usize, 1usize.min(n.saturating_sub(1)));
    for (i, item_i) in items.iter().enumerate() {
        let ri = get_rect(item_i);
        let ai = rect_area(ri);
        for (j, item_j) in items.iter().enumerate().skip(i + 1) {
            let rj = get_rect(item_j);
            let aj = rect_area(rj);
            let combined = rect_area(union_rect(ri, rj));
            let waste = combined.saturating_sub(ai).saturating_sub(aj);
            if waste >= best_waste {
                best_waste = waste;
                best_pair = (i, j);
            }
        }
    }
    best_pair
}

/// 2D R-Tree spatial index over `CellRect` regions with payload `T`.
///
/// Supports O(log N) point hit-testing, rectangle intersection, containment queries,
/// non-overlapping merge validation, and bulk structural row/col displacement rebuilds.
#[derive(Debug, Clone)]
pub struct RectSpatialIndex<T: Copy> {
    root: Option<RTreeNode<T>>,
    len: usize,
}

impl<T: Copy> Default for RectSpatialIndex<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> RectSpatialIndex<T> {
    pub fn new() -> Self {
        Self { root: None, len: 0 }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the height of the R-tree (0 when empty).
    pub fn tree_height(&self) -> usize {
        self.root.as_ref().map(|r| r.height()).unwrap_or(0)
    }

    /// Returns the tight global minimum bounding rectangle of all indexed entries.
    pub fn global_mbr(&self) -> Option<CellRect> {
        self.root.as_ref().map(|r| r.mbr)
    }

    /// Inserts `(rect, payload)` into the R-tree in O(log N) amortized time.
    pub fn insert(&mut self, rect: CellRect, payload: T) {
        let entry = SpatialEntry { rect, payload };
        self.len += 1;
        match &mut self.root {
            None => {
                let mut leaf = RTreeNode::new_leaf();
                leaf.mbr = rect;
                if let NodeKind::Leaf(ref mut items) = leaf.kind {
                    items.push(entry);
                }
                self.root = Some(leaf);
            }
            Some(root_node) => {
                if let Some(split_sibling) = root_node.insert(entry) {
                    let old_root = match self.root.take() {
                        Some(r) => r,
                        None => return,
                    };
                    let new_mbr = union_rect(old_root.mbr, split_sibling.mbr);
                    self.root = Some(RTreeNode {
                        mbr: new_mbr,
                        kind: NodeKind::Internal(vec![old_root, split_sibling]),
                    });
                }
            }
        }
    }

    /// Bulk-loads entries using Sort-Tile-Recursive (STR) packing for optimal spatial locality.
    pub fn bulk_load_str(mut entries: Vec<SpatialEntry<T>>) -> Self {
        if entries.is_empty() {
            return Self::new();
        }
        let total = entries.len();
        // Sort by center row first, slice into sqrt(N/M) vertical strips, then sort each strip by center col
        entries.sort_by_key(|e| (e.rect.min_row as u64 + e.rect.max_row as u64) >> 1);
        let leaf_count = total.div_ceil(MAX_NODE_ENTRIES);
        let strip_count = (leaf_count as f64).sqrt().ceil().max(1.0) as usize;
        let strip_size = total.div_ceil(strip_count);

        let mut leaves: Vec<RTreeNode<T>> = Vec::with_capacity(leaf_count);
        for strip in entries.chunks_mut(strip_size.max(1)) {
            strip.sort_by_key(|e| (e.rect.min_col as u32 + e.rect.max_col as u32) >> 1);
            for chunk in strip.chunks(MAX_NODE_ENTRIES) {
                let mut node = RTreeNode {
                    mbr: chunk[0].rect,
                    kind: NodeKind::Leaf(chunk.to_vec()),
                };
                node.recompute_mbr();
                leaves.push(node);
            }
        }

        let mut level = leaves;
        while level.len() > 1 {
            let mut next_level = Vec::with_capacity(level.len().div_ceil(MAX_NODE_ENTRIES));
            let mut iter = level.into_iter();
            loop {
                let mut group = Vec::with_capacity(MAX_NODE_ENTRIES);
                for _ in 0..MAX_NODE_ENTRIES {
                    if let Some(n) = iter.next() {
                        group.push(n);
                    } else {
                        break;
                    }
                }
                if group.is_empty() {
                    break;
                }
                let mut parent = RTreeNode {
                    mbr: group[0].mbr,
                    kind: NodeKind::Internal(group),
                };
                parent.recompute_mbr();
                next_level.push(parent);
            }
            level = next_level;
        }

        Self {
            root: level.into_iter().next(),
            len: total,
        }
    }

    /// Queries all indexed regions containing `addr`.
    pub fn query_point(&self, addr: CellAddr) -> Vec<SpatialEntry<T>> {
        let mut out = Vec::new();
        if let Some(ref r) = self.root {
            r.query_point(addr, &mut out);
        }
        out
    }

    /// Queries all indexed regions intersecting `target`.
    pub fn query_intersects(&self, target: CellRect) -> Vec<SpatialEntry<T>> {
        let mut out = Vec::new();
        if let Some(ref r) = self.root {
            r.query_intersects(target, &mut out);
        }
        out
    }

    /// Queries all indexed regions completely contained inside `container`.
    pub fn query_contained_by(&self, container: CellRect) -> Vec<SpatialEntry<T>> {
        let mut out = Vec::new();
        if let Some(ref r) = self.root {
            r.query_contained_by(container, &mut out);
        }
        out
    }

    /// Returns `true` iff any indexed region overlaps `target` (fast O(log N) merge conflict check).
    pub fn has_overlap(&self, target: CellRect) -> bool {
        !self.query_intersects(target).is_empty()
    }

    /// Collects all entries and rebuilds the tree after applying a structural row shift.
    /// Entries completely deleted (`deleted_start..=deleted_end`) are dropped cleanly.
    pub fn displace_rows(&mut self, at_row: u32, delta_rows: i32) {
        if delta_rows == 0 || self.root.is_none() {
            return;
        }
        let mut all = Vec::with_capacity(self.len);
        if let Some(ref r) = self.root {
            r.collect_all(&mut all);
        }
        let mut kept = Vec::with_capacity(all.len());
        for mut entry in all {
            if delta_rows > 0 {
                let d = delta_rows as u32;
                if entry.rect.min_row >= at_row {
                    entry.rect.min_row = entry.rect.min_row.saturating_add(d).min(EXCEL_MAX_ROWS);
                }
                if entry.rect.max_row >= at_row {
                    entry.rect.max_row = entry.rect.max_row.saturating_add(d).min(EXCEL_MAX_ROWS);
                }
                kept.push(entry);
            } else {
                let del_cnt = (-delta_rows) as u32;
                let del_end = at_row.saturating_add(del_cnt).saturating_sub(1);
                if entry.rect.max_row < at_row {
                    kept.push(entry);
                } else if entry.rect.min_row > del_end {
                    entry.rect.min_row -= del_cnt;
                    entry.rect.max_row -= del_cnt;
                    kept.push(entry);
                } else if entry.rect.min_row < at_row || entry.rect.max_row > del_end {
                    let new_min = if entry.rect.min_row < at_row {
                        entry.rect.min_row
                    } else {
                        at_row
                    };
                    let new_max = if entry.rect.max_row > del_end {
                        entry.rect.max_row - del_cnt
                    } else {
                        at_row.saturating_sub(1)
                    };
                    if new_min <= new_max {
                        entry.rect.min_row = new_min;
                        entry.rect.max_row = new_max;
                        kept.push(entry);
                    }
                }
            }
        }
        *self = Self::bulk_load_str(kept);
    }

    /// Collects all entries and rebuilds the tree after applying a structural column shift.
    pub fn displace_cols(&mut self, at_col: u16, delta_cols: i32) {
        if delta_cols == 0 || self.root.is_none() {
            return;
        }
        let mut all = Vec::with_capacity(self.len);
        if let Some(ref r) = self.root {
            r.collect_all(&mut all);
        }
        let mut kept = Vec::with_capacity(all.len());
        for mut entry in all {
            if delta_cols > 0 {
                let d = delta_cols as u16;
                if entry.rect.min_col >= at_col {
                    entry.rect.min_col = entry.rect.min_col.saturating_add(d).min(EXCEL_MAX_COLS);
                }
                if entry.rect.max_col >= at_col {
                    entry.rect.max_col = entry.rect.max_col.saturating_add(d).min(EXCEL_MAX_COLS);
                }
                kept.push(entry);
            } else {
                let del_cnt = (-delta_cols) as u16;
                let del_end = at_col.saturating_add(del_cnt).saturating_sub(1);
                if entry.rect.max_col < at_col {
                    kept.push(entry);
                } else if entry.rect.min_col > del_end {
                    entry.rect.min_col -= del_cnt;
                    entry.rect.max_col -= del_cnt;
                    kept.push(entry);
                } else if entry.rect.min_col < at_col || entry.rect.max_col > del_end {
                    let new_min = if entry.rect.min_col < at_col {
                        entry.rect.min_col
                    } else {
                        at_col
                    };
                    let new_max = if entry.rect.max_col > del_end {
                        entry.rect.max_col - del_cnt
                    } else {
                        at_col.saturating_sub(1)
                    };
                    if new_min <= new_max {
                        entry.rect.min_col = new_min;
                        entry.rect.max_col = new_max;
                        kept.push(entry);
                    }
                }
            }
        }
        *self = Self::bulk_load_str(kept);
    }

    /// Returns all entries currently indexed.
    pub fn entries(&self) -> Vec<SpatialEntry<T>> {
        let mut out = Vec::with_capacity(self.len);
        if let Some(ref r) = self.root {
            r.collect_all(&mut out);
        }
        out
    }

    pub fn clear(&mut self) {
        self.root = None;
        self.len = 0;
    }
}

/// Unified worksheet spatial directory accelerating hit-testing and viewport culling across
/// merges, conditional-formatting blocks, tables, and hyperlinks in one structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SheetRegionKind {
    Merge(u32),
    ConditionalFormat(u32),
    Table(u32),
    Hyperlink(u32),
    AutoFilter(u32),
}

/// Multi-layer worksheet spatial accelerator backed by `RectSpatialIndex<SheetRegionKind>`.
#[derive(Debug, Clone, Default)]
pub struct SheetSpatialDirectory {
    index: RectSpatialIndex<SheetRegionKind>,
}

impl SheetSpatialDirectory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a packed STR R-tree from a `SparseSheet`'s merges, conditional formats, hyperlinks, and autofilter.
    pub fn build_from_sheet(
        sheet: &crate::bitgrid::SparseSheet,
        tables: &[crate::bitgrid::TableSpec],
    ) -> Self {
        let mut entries = Vec::new();
        for (i, &m) in sheet.merges.iter().enumerate() {
            entries.push(SpatialEntry {
                rect: m,
                payload: SheetRegionKind::Merge(i as u32),
            });
        }
        for (i, cf) in sheet.conditional_formats.iter().enumerate() {
            for &r in &cf.sqref.0 {
                entries.push(SpatialEntry {
                    rect: r,
                    payload: SheetRegionKind::ConditionalFormat(i as u32),
                });
            }
        }
        for (i, hl) in sheet.hyperlinks.iter().enumerate() {
            entries.push(SpatialEntry {
                rect: hl.range,
                payload: SheetRegionKind::Hyperlink(i as u32),
            });
        }
        if let Some(ref af) = sheet.auto_filter {
            entries.push(SpatialEntry {
                rect: af.range,
                payload: SheetRegionKind::AutoFilter(0),
            });
        }
        for (i, t) in tables.iter().enumerate() {
            entries.push(SpatialEntry {
                rect: t.rect,
                payload: SheetRegionKind::Table(i as u32),
            });
        }
        Self {
            index: RectSpatialIndex::bulk_load_str(entries),
        }
    }

    /// Finds the merged region (if any) containing `addr` in O(log M).
    pub fn merge_at(&self, addr: CellAddr) -> Option<(u32, CellRect)> {
        for e in self.index.query_point(addr) {
            if let SheetRegionKind::Merge(idx) = e.payload {
                return Some((idx, e.rect));
            }
        }
        None
    }

    /// Finds all CF block indices applying to `addr` in O(log K).
    pub fn cf_blocks_at(&self, addr: CellAddr) -> Vec<u32> {
        let mut out = Vec::new();
        for e in self.index.query_point(addr) {
            if let SheetRegionKind::ConditionalFormat(idx) = e.payload {
                if !out.contains(&idx) {
                    out.push(idx);
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Finds all regions intersecting a visible viewport rectangle `viewport`.
    pub fn regions_in_viewport(&self, viewport: CellRect) -> Vec<SpatialEntry<SheetRegionKind>> {
        self.index.query_intersects(viewport)
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtree_str_bulk_load_queries_and_structural_displacement() {
        let mut entries = Vec::new();
        for i in 0..200u32 {
            let r1 = i * 5 + 1;
            let c1 = ((i % 20) as u16) * 3 + 1;
            entries.push(SpatialEntry {
                rect: CellRect::new(r1, c1, r1 + 2, c1 + 1).unwrap(),
                payload: i,
            });
        }
        let mut tree = RectSpatialIndex::bulk_load_str(entries);
        assert_eq!(tree.len(), 200);
        assert!(tree.tree_height() >= 2);

        let hits = tree.query_point(CellAddr { row: 52, col: 32 });
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].payload, 10);

        let range_hits = tree.query_intersects(CellRect::new(1, 1, 50, 64).unwrap());
        assert_eq!(range_hits.len(), 10);

        // Insert 10 rows at row 20 -> payload 10 (was rows 51..53) shifts to 61..63
        tree.displace_rows(20, 10);
        assert!(tree.query_point(CellAddr { row: 52, col: 32 }).is_empty());
        let shifted = tree.query_point(CellAddr { row: 62, col: 32 });
        assert_eq!(shifted.len(), 1);
        assert_eq!(shifted[0].payload, 10);

        // Delete rows 1..=10 -> removes entries 0 and 1
        tree.displace_rows(1, -10);
        assert_eq!(tree.len(), 198);
    }
}
