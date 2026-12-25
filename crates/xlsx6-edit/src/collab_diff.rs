use std::collections::BTreeMap;

use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId};

use crate::{EngineError, StylePatch, WorkbookEngine};

mod diff_merge;
mod ot;
pub use diff_merge::{apply_workbook_patch, diff_workbooks_to_patch, three_way_merge_workbooks};
pub use ot::{transform_op_against, transform_op_pair};

/// Unique identifier for a collaborating replica in an OT session.
pub type ReplicaId = u64;

/// Logical vector clock tracking per-replica operation sequence numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VectorClock {
    pub clocks: BTreeMap<ReplicaId, u64>,
}

impl VectorClock {
    /// Creates an empty vector clock with all replica counters at zero.
    pub fn new() -> Self {
        Self {
            clocks: BTreeMap::new(),
        }
    }

    /// Increments and returns the sequence counter for `replica`.
    pub fn tick(&mut self, replica: ReplicaId) -> u64 {
        let entry = self.clocks.entry(replica).or_insert(0);
        *entry += 1;
        *entry
    }

    /// Returns the recorded sequence counter for `replica` (or `0` if unseen).
    pub fn get(&self, replica: ReplicaId) -> u64 {
        self.clocks.get(&replica).copied().unwrap_or(0)
    }

    /// Takes the element-wise maximum of this vector clock and `other`.
    pub fn merge(&mut self, other: &VectorClock) {
        for (&rep, &seq) in &other.clocks {
            let entry = self.clocks.entry(rep).or_insert(0);
            if seq > *entry {
                *entry = seq;
            }
        }
    }

    /// Returns `true` if every entry in `self` is greater than or equal to the corresponding entry in `other`.
    pub fn dominates_or_equal(&self, other: &VectorClock) -> bool {
        other.clocks.iter().all(|(&rep, &seq)| self.get(rep) >= seq)
    }

    /// Returns `true` if neither clock dominates the other.
    pub fn is_concurrent_with(&self, other: &VectorClock) -> bool {
        !self.dominates_or_equal(other) && !other.dominates_or_equal(self)
    }
}

/// Atomic collaborative editing operation transformable via operational transformation (OT).
#[derive(Debug, Clone, PartialEq)]
pub enum CollabOp {
    NoOp,
    SetCellValue {
        sheet: SheetId,
        addr: CellAddr,
        value: CellValue,
    },
    SetCellFormula {
        sheet: SheetId,
        addr: CellAddr,
        formula: String,
    },
    ClearRange {
        sheet: SheetId,
        rect: CellRect,
    },
    PatchRangeStyle {
        sheet: SheetId,
        rect: CellRect,
        patch: StylePatch,
    },
    InsertRows {
        sheet: SheetId,
        at_row: u32,
        count: u32,
    },
    DeleteRows {
        sheet: SheetId,
        at_row: u32,
        count: u32,
    },
    InsertCols {
        sheet: SheetId,
        at_col: u16,
        count: u16,
    },
    DeleteCols {
        sheet: SheetId,
        at_col: u16,
        count: u16,
    },
    SetRowHeight {
        sheet: SheetId,
        row: u32,
        height_pt: f64,
    },
    SetColWidth {
        sheet: SheetId,
        col: u16,
        width_chars: f64,
    },
    SetRowsHidden {
        sheet: SheetId,
        min_row: u32,
        max_row: u32,
        hidden: bool,
    },
    SetColsHidden {
        sheet: SheetId,
        min_col: u16,
        max_col: u16,
        hidden: bool,
    },
    AddMerge {
        sheet: SheetId,
        rect: CellRect,
    },
    RemoveMerge {
        sheet: SheetId,
        rect: CellRect,
    },
    InsertSheet {
        at_index: usize,
        name: String,
    },
    RenameSheet {
        sheet: SheetId,
        new_name: String,
    },
    DeleteSheet {
        sheet: SheetId,
    },
    UpsertDefinedName {
        name: String,
        local_sheet: Option<SheetId>,
        formula: String,
    },
    DeleteDefinedName {
        name: String,
        local_sheet: Option<SheetId>,
    },
    SetCellNoteText {
        sheet: SheetId,
        addr: CellAddr,
        author: String,
        text: Option<String>,
    },
    Batch(Vec<CollabOp>),
}

/// Signed operation envelope carrying replica identity, sequence metadata, and vector clock.
#[derive(Debug, Clone, PartialEq)]
pub struct CollabEnvelope {
    pub author_replica: ReplicaId,
    pub author_seq: u64,
    pub base_server_rev: u64,
    pub clock: VectorClock,
    pub op: CollabOp,
}

/// Local replica session managing unacknowledged operations and OT convergence over a `WorkbookEngine`.
pub struct CollabReplicaSession {
    pub replica_id: ReplicaId,
    pub local_seq: u64,
    pub acknowledged_server_rev: u64,
    pub clock: VectorClock,
    pub unacked_buffer: Vec<CollabEnvelope>,
    pub engine: WorkbookEngine,
}

impl CollabReplicaSession {
    /// Initializes a new collaborative replica session wrapping `engine`.
    pub fn new(replica_id: ReplicaId, engine: WorkbookEngine) -> Self {
        Self {
            replica_id,
            local_seq: 0,
            acknowledged_server_rev: 0,
            clock: VectorClock::new(),
            unacked_buffer: Vec::new(),
            engine,
        }
    }

    /// Applies a local `CollabOp`, records it in the unacknowledged buffer, and returns its envelope.
    pub fn submit_local_op(&mut self, op: CollabOp) -> Result<CollabEnvelope, EngineError> {
        self.engine.apply_collab_op(&op)?;
        self.local_seq = self.clock.tick(self.replica_id);
        let env = CollabEnvelope {
            author_replica: self.replica_id,
            author_seq: self.local_seq,
            base_server_rev: self.acknowledged_server_rev,
            clock: self.clock.clone(),
            op,
        };
        self.unacked_buffer.push(env.clone());
        Ok(env)
    }

    /// Integrates a server-ordered broadcast envelope, transforming buffered local operations as needed.
    pub fn receive_server_broadcast(
        &mut self,
        server_rev: u64,
        remote: &CollabEnvelope,
    ) -> Result<(), EngineError> {
        self.clock.merge(&remote.clock);
        self.acknowledged_server_rev = server_rev;

        if remote.author_replica == self.replica_id {
            self.unacked_buffer
                .retain(|pending| pending.author_seq > remote.author_seq);
            return Ok(());
        }

        let mut incoming_op = remote.op.clone();
        let mut next_buffer = Vec::with_capacity(self.unacked_buffer.len());

        for mut pending in self.unacked_buffer.drain(..) {
            let remote_wins = remote.author_replica < self.replica_id;
            let transformed_incoming = transform_op_against(&incoming_op, &pending.op, remote_wins);
            let transformed_pending = transform_op_against(&pending.op, &incoming_op, !remote_wins);
            incoming_op = transformed_incoming;
            pending.op = transformed_pending;
            pending.base_server_rev = server_rev;
            next_buffer.push(pending);
        }

        self.unacked_buffer = next_buffer;
        self.engine.apply_collab_op(&incoming_op)
    }

    /// Computes a canonical FNV-1a digest of the replica's current workbook state.
    pub fn state_digest(&self) -> u64 {
        self.engine.workbook_canonical_digest_fnv1a()
    }
}

/// Cell-level before/after delta captured inside a `WorkbookPatch`.
#[derive(Debug, Clone, PartialEq)]
pub struct CellDiffHunk {
    pub sheet_name: String,
    pub addr: CellAddr,
    pub before_formula: Option<String>,
    pub before_value: CellValue,
    pub after_formula: Option<String>,
    pub after_value: CellValue,
}

/// Structural and cell-level diff patch representing changes between two workbooks.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkbookPatch {
    pub added_sheets: Vec<(usize, String)>,
    pub deleted_sheets: Vec<String>,
    pub cell_hunks: Vec<CellDiffHunk>,
    pub added_merges: Vec<(String, CellRect)>,
    pub removed_merges: Vec<(String, CellRect)>,
}

impl WorkbookPatch {
    /// Returns `true` if the patch contains no sheet, cell, or merge changes.
    pub fn is_empty(&self) -> bool {
        self.added_sheets.is_empty()
            && self.deleted_sheets.is_empty()
            && self.cell_hunks.is_empty()
            && self.added_merges.is_empty()
            && self.removed_merges.is_empty()
    }

    /// Produces the inverse patch that reverts this patch when applied.
    pub fn invert(&self) -> WorkbookPatch {
        let inv_hunks = self
            .cell_hunks
            .iter()
            .map(|h| CellDiffHunk {
                sheet_name: h.sheet_name.clone(),
                addr: h.addr,
                before_formula: h.after_formula.clone(),
                before_value: h.after_value.clone(),
                after_formula: h.before_formula.clone(),
                after_value: h.before_value.clone(),
            })
            .collect();
        let inv_added: Vec<(usize, String)> = self
            .deleted_sheets
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.clone()))
            .collect();
        let inv_deleted: Vec<String> = self.added_sheets.iter().map(|(_, s)| s.clone()).collect();
        WorkbookPatch {
            added_sheets: inv_added,
            deleted_sheets: inv_deleted,
            cell_hunks: inv_hunks,
            added_merges: self.removed_merges.clone(),
            removed_merges: self.added_merges.clone(),
        }
    }
}

/// Strategy for resolving concurrent cell edits during a three-way workbook merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResolutionPolicy {
    PreferOurs,
    PreferTheirs,
    KeepConflictMarkers,
}

/// Record describing a single cell conflict detected during a three-way merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflictRecord {
    pub sheet_name: String,
    pub addr: CellAddr,
    pub base_repr: String,
    pub ours_repr: String,
    pub theirs_repr: String,
}

/// Summary report of hunks applied and conflicts encountered during a three-way workbook merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreeWayMergeReport {
    pub applied_ours_hunks: usize,
    pub applied_theirs_hunks: usize,
    pub conflicts: Vec<MergeConflictRecord>,
}
