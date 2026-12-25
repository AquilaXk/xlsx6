//! Compact columnar run-length encoded (RLE) worksheet snapshot codec, invertible delta
//! undo journal with savepoints, and deterministic FNV-1a 128-bit state fingerprinting for
//! multi-replica OT/CRDT convergence checks and low-memory undo histories.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::collections::BTreeMap;

use crate::bitgrid::{CalcError, CellValue, SparseSheet, StoredCell};
use crate::coord::{CellAddr, GridError, StyleId};

/// Compact binary tag for serialized `CellValue` payloads inside columnar RLE snapshots.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueTag {
    Blank = 0,
    Number = 1,
    Text = 2,
    BoolFalse = 3,
    BoolTrue = 4,
    Error = 5,
}

/// A single invertible cell delta entry inside a coalesced journal transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct CellDelta {
    pub addr: CellAddr,
    pub before: Option<StoredCell>,
    pub after: Option<StoredCell>,
}

/// Named transaction record grouping one or more cell deltas with a monotonic sequence number.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalTransaction {
    pub seq: u64,
    pub label: String,
    pub deltas: Vec<CellDelta>,
}

/// Memory-bounded invertible undo/redo journal supporting transaction coalescing and named savepoints.
#[derive(Debug, Clone)]
pub struct SheetUndoJournal {
    max_transactions: usize,
    next_seq: u64,
    undo_stack: Vec<JournalTransaction>,
    redo_stack: Vec<JournalTransaction>,
    savepoints: BTreeMap<String, u64>,
}

impl Default for SheetUndoJournal {
    fn default() -> Self {
        Self::with_capacity(256)
    }
}

impl SheetUndoJournal {
    pub fn with_capacity(max_transactions: usize) -> Self {
        Self {
            max_transactions: max_transactions.max(1),
            next_seq: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            savepoints: BTreeMap::new(),
        }
    }

    /// Records a non-empty transaction, coalescing duplicate writes to the same `CellAddr`
    /// within the transaction so only `(initial_before, final_after)` is stored.
    pub fn commit(&mut self, label: impl Into<String>, raw_deltas: Vec<CellDelta>) -> Option<u64> {
        if raw_deltas.is_empty() {
            return None;
        }
        let mut by_addr: BTreeMap<CellAddr, (Option<StoredCell>, Option<StoredCell>)> =
            BTreeMap::new();
        for d in raw_deltas {
            by_addr
                .entry(d.addr)
                .and_modify(|entry| entry.1 = d.after.clone())
                .or_insert((d.before, d.after));
        }
        let coalesced: Vec<CellDelta> = by_addr
            .into_iter()
            .filter_map(|(addr, (before, after))| {
                if before == after {
                    None
                } else {
                    Some(CellDelta {
                        addr,
                        before,
                        after,
                    })
                }
            })
            .collect();
        if coalesced.is_empty() {
            return None;
        }

        let seq = self.next_seq;
        self.next_seq += 1;
        self.redo_stack.clear();
        self.undo_stack.push(JournalTransaction {
            seq,
            label: label.into(),
            deltas: coalesced,
        });
        while self.undo_stack.len() > self.max_transactions {
            self.undo_stack.remove(0);
        }
        Some(seq)
    }

    /// Creates a named savepoint pointing at the current committed transaction sequence.
    pub fn create_savepoint(&mut self, name: impl Into<String>) -> u64 {
        let cur = self.current_seq();
        self.savepoints.insert(name.into(), cur);
        cur
    }

    /// Current top sequence number (`0` if empty).
    #[inline]
    pub fn current_seq(&self) -> u64 {
        self.undo_stack.last().map(|t| t.seq).unwrap_or(0)
    }

    /// Undoes the latest transaction against `sheet`.
    pub fn undo(&mut self, sheet: &mut SparseSheet) -> Option<String> {
        let tx = self.undo_stack.pop()?;
        for d in tx.deltas.iter().rev() {
            match &d.before {
                Some(cell) => sheet.set_cell(d.addr, cell.clone()),
                None => {
                    sheet.clear_cell(d.addr);
                }
            }
        }
        let label = tx.label.clone();
        self.redo_stack.push(tx);
        Some(label)
    }

    /// Redoes the latest undone transaction against `sheet`.
    pub fn redo(&mut self, sheet: &mut SparseSheet) -> Option<String> {
        let tx = self.redo_stack.pop()?;
        for d in &tx.deltas {
            match &d.after {
                Some(cell) => sheet.set_cell(d.addr, cell.clone()),
                None => {
                    sheet.clear_cell(d.addr);
                }
            }
        }
        let label = tx.label.clone();
        self.undo_stack.push(tx);
        Some(label)
    }

    /// Rolls back `sheet` step-by-step to a named savepoint. Returns number of undone transactions.
    pub fn rollback_to_savepoint(
        &mut self,
        name: &str,
        sheet: &mut SparseSheet,
    ) -> Result<usize, crate::GridError> {
        let target_seq = self
            .savepoints
            .get(name)
            .copied()
            .ok_or_else(|| crate::GridError::SavepointNotFound(name.to_owned()))?;
        let mut count = 0usize;
        while self.current_seq() > target_seq {
            if self.undo(sheet).is_none() {
                break;
            }
            count += 1;
        }
        Ok(count)
    }

    #[inline]
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    #[inline]
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }
}

/// Columnar RLE-compressed snapshot of a `SparseSheet`'s cell population (values, formulas, styles).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnarSheetSnapshot {
    pub sheet_name: String,
    pub cell_count: u32,
    /// Delta-varint encoded row/col coordinates.
    pub coords_stream: Vec<u8>,
    /// RLE-encoded `StyleId` stream (`(count_varint, style_id_varint)`).
    pub styles_rle: Vec<u8>,
    /// Packed cell value + optional formula stream.
    pub values_stream: Vec<u8>,
    /// Deterministic 128-bit FNV-1a state hash for fast equality / CRDT sync checks.
    pub fingerprint_128: u128,
}

impl ColumnarSheetSnapshot {
    pub fn encoded_bytes(&self) -> usize {
        self.coords_stream.len() + self.styles_rle.len() + self.values_stream.len()
    }
}

fn push_varint_u64(buf: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        buf.push(((v as u8) & 0x7F) | 0x80);
        v >>= 7;
    }
    buf.push(v as u8);
}

fn read_varint_u64(buf: &[u8], pos: &mut usize) -> Result<u64, GridError> {
    let mut out = 0u64;
    let mut shift = 0u32;
    loop {
        let b = *buf
            .get(*pos)
            .ok_or_else(|| GridError::SnapshotDecode("truncated varint".to_owned()))?;
        *pos += 1;
        out |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(out);
        }
        shift += 7;
        if shift >= 64 {
            return Err(GridError::SnapshotDecode("varint overflow".to_owned()));
        }
    }
}

fn calc_error_to_u8(e: CalcError) -> u8 {
    match e {
        CalcError::DivZero => 0,
        CalcError::Value => 1,
        CalcError::Ref => 2,
        CalcError::Name => 3,
        CalcError::Num => 4,
        CalcError::NotAvailable => 5,
        CalcError::Cycle => 6,
        CalcError::Spill => 7,
        CalcError::Calc => 8,
        CalcError::Null => 9,
        CalcError::Blocked => 10,
        CalcError::Connect => 11,
    }
}

fn u8_to_calc_error(b: u8) -> CalcError {
    match b {
        0 => CalcError::DivZero,
        1 => CalcError::Value,
        2 => CalcError::Ref,
        3 => CalcError::Name,
        4 => CalcError::Num,
        5 => CalcError::NotAvailable,
        6 => CalcError::Cycle,
        7 => CalcError::Spill,
        8 => CalcError::Calc,
        9 => CalcError::Null,
        10 => CalcError::Blocked,
        _ => CalcError::Connect,
    }
}

/// Computes a deterministic 128-bit FNV-1a fingerprint over every populated cell in `sheet`.
pub fn fingerprint_sheet_128(sheet: &SparseSheet) -> u128 {
    const FNV_OFFSET_128: u128 = 0x6C62_272E_07BB_0142_62B8_2175_6295_C58D;
    const FNV_PRIME_128: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    let mut h = FNV_OFFSET_128;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u128;
            h = h.wrapping_mul(FNV_PRIME_128);
        }
    };
    feed(sheet.name.as_bytes());
    if let Some(ext) = sheet.extent() {
        for (addr, cell) in
            sheet.iter_populated_in_rect(ext.min_row, ext.min_col, ext.max_row, ext.max_col)
        {
            feed(&addr.row.to_le_bytes());
            feed(&addr.col.to_le_bytes());
            feed(&cell.style.0.to_le_bytes());
            feed(&[u8::from(cell.is_spill_ghost)]);
            if let Some(ref f) = cell.raw_formula {
                feed(&[1]);
                feed(f.as_bytes());
            } else {
                feed(&[0]);
            }
            match &cell.value {
                CellValue::Blank => feed(&[0]),
                CellValue::Number(n) => {
                    let norm = if *n == 0.0 { 0.0f64 } else { *n };
                    feed(&[1]);
                    feed(&norm.to_bits().to_le_bytes());
                }
                CellValue::Text(s) => {
                    feed(&[2]);
                    feed(&(s.len() as u32).to_le_bytes());
                    feed(s.as_bytes());
                }
                CellValue::Bool(b) => feed(&[3, u8::from(*b)]),
                CellValue::Error(e) => feed(&[4, calc_error_to_u8(*e)]),
            }
        }
    }
    h
}

/// Encodes all populated cells of `sheet` into a compact delta-varint + RLE `ColumnarSheetSnapshot`.
pub fn encode_columnar_snapshot(sheet: &SparseSheet) -> ColumnarSheetSnapshot {
    let mut coords_stream = Vec::new();
    let mut styles_rle = Vec::new();
    let mut values_stream = Vec::new();
    let mut cell_count = 0u32;

    if let Some(ext) = sheet.extent() {
        let cells =
            sheet.iter_populated_in_rect(ext.min_row, ext.min_col, ext.max_row, ext.max_col);
        cell_count = cells.len() as u32;

        let mut prev_linear = 0u64;
        let mut rle_style: Option<(u16, u32)> = None;

        for (addr, cell) in cells {
            // 1. Delta-varint linear coordinate
            let linear = ((addr.row as u64 - 1) << 14) | (addr.col as u64 - 1);
            push_varint_u64(&mut coords_stream, linear.saturating_sub(prev_linear));
            prev_linear = linear;

            // 2. RLE style stream
            match rle_style {
                Some((sid, ref mut run)) if sid == cell.style.0 => {
                    *run += 1;
                }
                Some((sid, run)) => {
                    push_varint_u64(&mut styles_rle, run as u64);
                    push_varint_u64(&mut styles_rle, sid as u64);
                    rle_style = Some((cell.style.0, 1));
                }
                None => {
                    rle_style = Some((cell.style.0, 1));
                }
            }

            // 3. Tagged value + optional formula
            let has_formula = u8::from(cell.raw_formula.is_some());
            let is_ghost = u8::from(cell.is_spill_ghost);
            let vtag = match &cell.value {
                CellValue::Blank => ValueTag::Blank as u8,
                CellValue::Number(_) => ValueTag::Number as u8,
                CellValue::Text(_) => ValueTag::Text as u8,
                CellValue::Bool(false) => ValueTag::BoolFalse as u8,
                CellValue::Bool(true) => ValueTag::BoolTrue as u8,
                CellValue::Error(_) => ValueTag::Error as u8,
            };
            values_stream.push((vtag & 0x0F) | (has_formula << 4) | (is_ghost << 5));
            match &cell.value {
                CellValue::Number(n) => values_stream.extend_from_slice(&n.to_bits().to_le_bytes()),
                CellValue::Text(s) => {
                    push_varint_u64(&mut values_stream, s.len() as u64);
                    values_stream.extend_from_slice(s.as_bytes());
                }
                CellValue::Error(e) => values_stream.push(calc_error_to_u8(*e)),
                _ => {}
            }
            if let Some(ref f) = cell.raw_formula {
                push_varint_u64(&mut values_stream, f.len() as u64);
                values_stream.extend_from_slice(f.as_bytes());
            }
        }
        if let Some((sid, run)) = rle_style {
            push_varint_u64(&mut styles_rle, run as u64);
            push_varint_u64(&mut styles_rle, sid as u64);
        }
    }

    ColumnarSheetSnapshot {
        sheet_name: sheet.name.clone(),
        cell_count,
        coords_stream,
        styles_rle,
        values_stream,
        fingerprint_128: fingerprint_sheet_128(sheet),
    }
}

/// Decodes a `ColumnarSheetSnapshot` back into a fresh `SparseSheet` and verifies its 128-bit fingerprint.
pub fn decode_columnar_snapshot(snap: &ColumnarSheetSnapshot) -> Result<SparseSheet, GridError> {
    let mut sheet = SparseSheet::new(&snap.sheet_name);
    let mut c_pos = 0usize;
    let mut s_pos = 0usize;
    let mut v_pos = 0usize;

    let mut prev_linear = 0u64;
    let mut cur_style = 0u16;
    let mut cur_style_rem = 0u32;

    for _ in 0..snap.cell_count {
        let delta = read_varint_u64(&snap.coords_stream, &mut c_pos)?;
        let linear = prev_linear.saturating_add(delta);
        prev_linear = linear;
        let row = ((linear >> 14) + 1) as u32;
        let col = ((linear & 0x3FFF) + 1) as u16;
        let addr = CellAddr::new(row, col)?;

        if cur_style_rem == 0 {
            cur_style_rem = read_varint_u64(&snap.styles_rle, &mut s_pos)? as u32;
            cur_style = read_varint_u64(&snap.styles_rle, &mut s_pos)? as u16;
        }
        cur_style_rem = cur_style_rem.saturating_sub(1);

        let flags = *snap
            .values_stream
            .get(v_pos)
            .ok_or_else(|| GridError::SnapshotDecode("truncated value tag".to_owned()))?;
        v_pos += 1;
        let vtag = flags & 0x0F;
        let has_formula = (flags & 0x10) != 0;
        let is_spill_ghost = (flags & 0x20) != 0;

        let value = match vtag {
            0 => CellValue::Blank,
            1 => {
                let s = snap
                    .values_stream
                    .get(v_pos..v_pos + 8)
                    .ok_or_else(|| GridError::SnapshotDecode("truncated f64".to_owned()))?;
                v_pos += 8;
                CellValue::Number(f64::from_le_bytes([
                    s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
                ]))
            }
            2 => {
                let len = read_varint_u64(&snap.values_stream, &mut v_pos)? as usize;
                let s = snap
                    .values_stream
                    .get(v_pos..v_pos + len)
                    .ok_or_else(|| GridError::SnapshotDecode("truncated string".to_owned()))?;
                v_pos += len;
                let txt = std::str::from_utf8(s)
                    .map_err(|_| GridError::SnapshotDecode("invalid utf-8 text".to_owned()))?
                    .to_owned();
                CellValue::Text(txt)
            }
            3 => CellValue::Bool(false),
            4 => CellValue::Bool(true),
            5 => {
                let eb = *snap
                    .values_stream
                    .get(v_pos)
                    .ok_or_else(|| GridError::SnapshotDecode("truncated err".to_owned()))?;
                v_pos += 1;
                CellValue::Error(u8_to_calc_error(eb))
            }
            other => {
                return Err(GridError::SnapshotDecode(format!(
                    "unknown value tag {}",
                    other
                )))
            }
        };

        let raw_formula = if has_formula {
            let flen = read_varint_u64(&snap.values_stream, &mut v_pos)? as usize;
            let fs = snap
                .values_stream
                .get(v_pos..v_pos + flen)
                .ok_or_else(|| GridError::SnapshotDecode("truncated formula".to_owned()))?;
            v_pos += flen;
            Some(
                std::str::from_utf8(fs)
                    .map_err(|_| GridError::SnapshotDecode("invalid utf-8 formula".to_owned()))?
                    .to_owned(),
            )
        } else {
            None
        };

        sheet.set_cell(
            addr,
            StoredCell {
                raw_formula,
                value,
                style: StyleId(cur_style),
                is_spill_ghost,
            },
        );
    }

    let decoded_fp = fingerprint_sheet_128(&sheet);
    if decoded_fp != snap.fingerprint_128 {
        return Err(GridError::SnapshotDecode(format!(
            "snapshot fingerprint mismatch: expected {:032x}, got {:032x}",
            snap.fingerprint_128, decoded_fp
        )));
    }
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columnar_snapshot_rle_roundtrip_and_undo_journal_savepoints() {
        let mut sheet = SparseSheet::new("Ledger");
        for r in 1..=500u32 {
            sheet.set_cell(
                CellAddr { row: r, col: 1 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number((r as f64) * 1.5),
                    style: StyleId(3),
                    is_spill_ghost: false,
                },
            );
            sheet.set_cell(
                CellAddr { row: r, col: 2 },
                StoredCell {
                    raw_formula: Some(format!("=A{}*2", r)),
                    value: CellValue::Number((r as f64) * 3.0),
                    style: StyleId(3),
                    is_spill_ghost: false,
                },
            );
        }

        let snap = encode_columnar_snapshot(&sheet);
        assert_eq!(snap.cell_count, 1_000);
        // RLE compresses 1,000 identical StyleId(3) entries into just 3 bytes!
        assert!(
            snap.styles_rle.len() <= 4,
            "styles_rle={}",
            snap.styles_rle.len()
        );

        let restored = decode_columnar_snapshot(&snap).expect("snapshot decode");
        assert_eq!(restored.populated_count(), 1_000);
        assert_eq!(fingerprint_sheet_128(&restored), snap.fingerprint_128);

        // Journal savepoint & coalescing check
        let mut journal = SheetUndoJournal::default();
        let a1 = CellAddr { row: 1, col: 1 };
        let orig = sheet.get(a1).cloned();
        let sp = journal.create_savepoint("before_edits");
        assert_eq!(sp, 0);

        let mid = StoredCell {
            raw_formula: None,
            value: CellValue::Number(99.0),
            style: StyleId(3),
            is_spill_ghost: false,
        };
        let fin = StoredCell {
            raw_formula: None,
            value: CellValue::Number(777.0),
            style: StyleId(3),
            is_spill_ghost: false,
        };
        sheet.set_cell(a1, fin.clone());
        journal.commit(
            "coalesced",
            vec![
                CellDelta {
                    addr: a1,
                    before: orig.clone(),
                    after: Some(mid.clone()),
                },
                CellDelta {
                    addr: a1,
                    before: Some(mid),
                    after: Some(fin),
                },
            ],
        );
        assert_eq!(sheet.get_value(a1), CellValue::Number(777.0));
        let undone = journal
            .rollback_to_savepoint("before_edits", &mut sheet)
            .unwrap();
        assert_eq!(undone, 1);
        assert_eq!(sheet.get(a1), orig.as_ref());
    }
}
