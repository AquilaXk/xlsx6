#[cfg(test)]
use super::*;

fn addr(r: u32, c: u16) -> CellAddr {
    CellAddr::new(r, c).expect("valid addr")
}

#[test]
fn epoch_dep_group_bitmask_and_volatile_invalidation() {
    let mut store = EpochCacheStore::default();
    let s0 = SheetId(0);

    let mut tag_a = DependencyTag::pure(DepGroupMask::single(3).union(DepGroupMask::single(17)));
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

    let tag_b =
        DependencyTag::pure(DepGroupMask::single(5)).with_volatile(VolatileClass::TimeDependent);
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
