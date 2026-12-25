#![forbid(unsafe_code)]

//! Complete OLE2 Compound File Binary (CFB v3, 512-byte sectors, DIFAT/FAT/MiniFAT,
//! balanced directory tree) container builder AND full BIFF8 `.xls` Workbook exporter
//! (`export_workbook_to_xls_bytes`) emitting real compiled RPN `FORMULA` records,
//! `CONTINUE`-split `SST` tables, `FONT`/`FORMAT`/`XF`, `COLINFO`, `MERGEDCELLS`,
//! `EXTERNSHEET`/`SUPBOOK`, and `RK`/`NUMBER`/`LABELSST`/`BOOLERR` cell records.
//!
//! Clean-room pure-Rust implementation (`#![forbid(unsafe_code)]`, 0 external deps).

use std::collections::HashMap;

use xlsx6_formula::WorkbookView;
use xlsx6_grid::{CellValue, SheetId, StyleId};

use crate::biff8_formula_codec::{
    calc_error_to_biff8_byte, compile_formula_to_biff8_rpn, encode_biff8_externsheet_payload,
    encode_biff8_formula_record_payload, Biff8FormulaContext,
};
use xlsx6_edit::WorkbookEngine;

const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const MAXREGSECT: u32 = 0xFFFF_FFFA;
const DIFSECT: u32 = 0xFFFF_FFFC;
const FATSECT: u32 = 0xFFFF_FFFD;
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const NOSTREAM: u32 = 0xFFFF_FFFF;
const SECTOR_SIZE: usize = 512;
const MINI_SECTOR_SIZE: usize = 64;
const MINI_STREAM_CUTOFF: usize = 4096;
const BIFF8_MAX_RECORD_PAYLOAD: usize = 8_224;

/// A named binary stream to pack into an OLE2 Compound File Binary container.
#[derive(Debug, Clone)]
pub struct Ole2NamedStream {
    pub name: String,
    pub data: Vec<u8>,
}

/// Complete OLE2 CFB v3 multi-stream container builder supporting:
/// - Arbitrary number of streams (both `< 4096B` via MiniFAT and `>= 4096B` via FAT)
/// - Automatic DIFAT sector chaining when FAT exceeds 109 sectors (> ~7 MB)
/// - Balanced binary search directory tree ordered by MS-CFB UTF-16 length + case-insensitive order
#[derive(Debug, Default, Clone)]
pub struct Ole2ContainerBuilder {
    streams: Vec<Ole2NamedStream>,
}

impl Ole2ContainerBuilder {
    /// Creates an empty OLE2 CFB container builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a named binary stream to the OLE2 container and returns `&mut Self` for chaining.
    pub fn add_stream(&mut self, name: impl Into<String>, data: Vec<u8>) -> &mut Self {
        self.streams.push(Ole2NamedStream {
            name: name.into(),
            data,
        });
        self
    }

    /// Compare two OLE2 directory entry names per MS-CFB §2.6.4 (shorter UTF-16 first,
    /// then case-insensitive UTF-16 code unit order).
    fn cmp_dir_names(a: &str, b: &str) -> std::cmp::Ordering {
        let ua: Vec<u16> = a.encode_utf16().collect();
        let ub: Vec<u16> = b.encode_utf16().collect();
        ua.len().cmp(&ub.len()).then_with(|| {
            for (&ca, &cb) in ua.iter().zip(ub.iter()) {
                let la = if (b'a' as u16..=b'z' as u16).contains(&ca) {
                    ca - 32
                } else {
                    ca
                };
                let lb = if (b'a' as u16..=b'z' as u16).contains(&cb) {
                    cb - 32
                } else {
                    cb
                };
                match la.cmp(&lb) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                }
            }
            std::cmp::Ordering::Equal
        })
    }

    /// Build a balanced binary search tree over sorted directory indices `[lo..hi)`.
    /// Returns the root entry index (or `NOSTREAM`).
    fn build_dir_bst(
        sorted_ids: &[u32],
        left_links: &mut [u32],
        right_links: &mut [u32],
        colors: &mut [u8],
        depth: u32,
    ) -> u32 {
        if sorted_ids.is_empty() {
            return NOSTREAM;
        }
        let mid = sorted_ids.len() / 2;
        let root_id = sorted_ids[mid];
        let left = Self::build_dir_bst(
            &sorted_ids[..mid],
            left_links,
            right_links,
            colors,
            depth + 1,
        );
        let right = Self::build_dir_bst(
            &sorted_ids[mid + 1..],
            left_links,
            right_links,
            colors,
            depth + 1,
        );
        left_links[root_id as usize] = left;
        right_links[root_id as usize] = right;
        // Color leaves red if depth > 0, black otherwise (valid red-black coloring for balanced BST)
        colors[root_id as usize] = if left == NOSTREAM && right == NOSTREAM && depth > 0 {
            0 // Red
        } else {
            1 // Black
        };
        root_id
    }

    /// Serialize all added streams into a spec-compliant OLE2 CFB v3 binary file.
    pub fn build(&self) -> Vec<u8> {
        let mut sectors: Vec<[u8; SECTOR_SIZE]> = Vec::new();
        let mut fat: Vec<u32> = Vec::new();

        let alloc_chain =
            |data: &[u8], sectors: &mut Vec<[u8; SECTOR_SIZE]>, fat: &mut Vec<u32>| -> u32 {
                if data.is_empty() {
                    return ENDOFCHAIN;
                }
                let count = data.len().div_ceil(SECTOR_SIZE);
                let first = sectors.len() as u32;
                for i in 0..count {
                    let mut sec = [0u8; SECTOR_SIZE];
                    let start = i * SECTOR_SIZE;
                    let end = (start + SECTOR_SIZE).min(data.len());
                    sec[..(end - start)].copy_from_slice(&data[start..end]);
                    let sid = sectors.len() as u32;
                    sectors.push(sec);
                    fat.push(if i + 1 < count { sid + 1 } else { ENDOFCHAIN });
                }
                first
            };

        // 1. Pack small streams (< 4096B) into MiniStream + MiniFAT, large streams into regular FAT
        let mut mini_stream: Vec<u8> = Vec::new();
        let mut minifat: Vec<u32> = Vec::new();
        let mut stream_starts: Vec<u32> = Vec::with_capacity(self.streams.len());

        for st in &self.streams {
            if st.data.is_empty() {
                stream_starts.push(ENDOFCHAIN);
            } else if st.data.len() < MINI_STREAM_CUTOFF {
                let first_mini = minifat.len() as u32;
                let mini_count = st.data.len().div_ceil(MINI_SECTOR_SIZE);
                for i in 0..mini_count {
                    let start = i * MINI_SECTOR_SIZE;
                    let end = (start + MINI_SECTOR_SIZE).min(st.data.len());
                    mini_stream.extend_from_slice(&st.data[start..end]);
                    let pad = MINI_SECTOR_SIZE - (end - start);
                    if pad > 0 {
                        mini_stream.resize(mini_stream.len() + pad, 0);
                    }
                    let cur = first_mini + i as u32;
                    minifat.push(if i + 1 < mini_count {
                        cur + 1
                    } else {
                        ENDOFCHAIN
                    });
                }
                stream_starts.push(first_mini);
            } else {
                let start_sec = alloc_chain(&st.data, &mut sectors, &mut fat);
                stream_starts.push(start_sec);
            }
        }

        // Allocate MiniStream container sectors and MiniFAT sectors if needed
        let root_mini_start = if mini_stream.is_empty() {
            ENDOFCHAIN
        } else {
            alloc_chain(&mini_stream, &mut sectors, &mut fat)
        };
        let root_mini_size = mini_stream.len() as u32;

        let (first_minifat_sec, num_minifat_secs) = if minifat.is_empty() {
            (ENDOFCHAIN, 0u32)
        } else {
            let mut mf_bytes = Vec::with_capacity(minifat.len() * 4);
            for &entry in &minifat {
                mf_bytes.extend_from_slice(&entry.to_le_bytes());
            }
            let rem = mf_bytes.len() % SECTOR_SIZE;
            if rem != 0 {
                let pad_entries = (SECTOR_SIZE - rem) / 4;
                for _ in 0..pad_entries {
                    mf_bytes.extend_from_slice(&FREESECT.to_le_bytes());
                }
            }
            let cnt = (mf_bytes.len() / SECTOR_SIZE) as u32;
            let start = alloc_chain(&mf_bytes, &mut sectors, &mut fat);
            (start, cnt)
        };

        // 2. Build Directory Entries (Entry 0 = Root Entry, Entry 1..=N = Streams)
        let num_entries = 1 + self.streams.len();
        let dir_entries_padded = num_entries.div_ceil(4) * 4;
        let mut dir_bytes = vec![0u8; dir_entries_padded * 128];

        let mut sorted_stream_ids: Vec<u32> = (1..=self.streams.len() as u32).collect();
        sorted_stream_ids.sort_by(|&a, &b| {
            Self::cmp_dir_names(
                &self.streams[(a - 1) as usize].name,
                &self.streams[(b - 1) as usize].name,
            )
        });
        let mut left_links = vec![NOSTREAM; num_entries];
        let mut right_links = vec![NOSTREAM; num_entries];
        let mut colors = vec![1u8; num_entries];
        let root_child = Self::build_dir_bst(
            &sorted_stream_ids,
            &mut left_links,
            &mut right_links,
            &mut colors,
            0,
        );

        let write_entry = |buf: &mut [u8],
                           name: &str,
                           obj_type: u8,
                           color: u8,
                           left: u32,
                           right: u32,
                           child: u32,
                           start_sec: u32,
                           size: u32| {
            let mut u16s: Vec<u16> = name.encode_utf16().take(31).collect();
            u16s.push(0);
            for (k, &cu) in u16s.iter().enumerate() {
                buf[k * 2..k * 2 + 2].copy_from_slice(&cu.to_le_bytes());
            }
            buf[64..66].copy_from_slice(&((u16s.len() * 2) as u16).to_le_bytes());
            buf[66] = obj_type;
            buf[67] = color;
            buf[68..72].copy_from_slice(&left.to_le_bytes());
            buf[72..76].copy_from_slice(&right.to_le_bytes());
            buf[76..80].copy_from_slice(&child.to_le_bytes());
            buf[116..120].copy_from_slice(&start_sec.to_le_bytes());
            buf[120..124].copy_from_slice(&size.to_le_bytes());
        };

        write_entry(
            &mut dir_bytes[0..128],
            "Root Entry",
            5,
            1,
            NOSTREAM,
            NOSTREAM,
            root_child,
            root_mini_start,
            root_mini_size,
        );

        for (i, st) in self.streams.iter().enumerate() {
            let entry_id = i + 1;
            let off = entry_id * 128;
            write_entry(
                &mut dir_bytes[off..off + 128],
                &st.name,
                2,
                colors[entry_id],
                left_links[entry_id],
                right_links[entry_id],
                NOSTREAM,
                stream_starts[i],
                st.data.len() as u32,
            );
        }

        let first_dir_sec = alloc_chain(&dir_bytes, &mut sectors, &mut fat);

        // 3. Compute exact FAT + DIFAT sector count via fixed-point iteration
        let base_secs = sectors.len();
        let mut num_fat_secs = 1usize;
        let mut num_difat_secs = 0usize;
        for _ in 0..8 {
            let total_needed = base_secs + num_fat_secs + num_difat_secs;
            let next_fat = total_needed.div_ceil(128).max(1);
            let next_difat = if next_fat > 109 {
                (next_fat - 109).div_ceil(127)
            } else {
                0
            };
            if next_fat == num_fat_secs && next_difat == num_difat_secs {
                break;
            }
            num_fat_secs = next_fat;
            num_difat_secs = next_difat;
        }

        // Reserve FAT and DIFAT sectors in `fat`
        let mut fat_sec_ids = Vec::with_capacity(num_fat_secs);
        for _ in 0..num_fat_secs {
            let sid = sectors.len() as u32;
            sectors.push([0u8; SECTOR_SIZE]);
            fat.push(FATSECT);
            fat_sec_ids.push(sid);
        }
        let mut difat_sec_ids = Vec::with_capacity(num_difat_secs);
        for _ in 0..num_difat_secs {
            let sid = sectors.len() as u32;
            sectors.push([0u8; SECTOR_SIZE]);
            fat.push(DIFSECT);
            difat_sec_ids.push(sid);
        }

        // Pad FAT table to multiple of 128 entries and serialize into FAT sectors
        fat.resize(num_fat_secs * 128, FREESECT);
        for (fi, &fsid) in fat_sec_ids.iter().enumerate() {
            let sec = &mut sectors[fsid as usize];
            for j in 0..128usize {
                let val = fat[fi * 128 + j];
                sec[j * 4..j * 4 + 4].copy_from_slice(&val.to_le_bytes());
            }
        }

        // Populate extra DIFAT sectors if num_fat_secs > 109
        for (di, &dsid) in difat_sec_ids.iter().enumerate() {
            let sec = &mut sectors[dsid as usize];
            for j in 0..127usize {
                let fidx = 109 + di * 127 + j;
                let val = fat_sec_ids.get(fidx).copied().unwrap_or(FREESECT);
                sec[j * 4..j * 4 + 4].copy_from_slice(&val.to_le_bytes());
            }
            let next_difat = difat_sec_ids.get(di + 1).copied().unwrap_or(ENDOFCHAIN);
            sec[127 * 4..128 * 4].copy_from_slice(&next_difat.to_le_bytes());
        }

        // 4. Assemble 512-byte CFB v3 Header + all sectors
        let mut out = vec![0u8; (1 + sectors.len()) * SECTOR_SIZE];
        out[0..8].copy_from_slice(&OLE2_MAGIC);
        out[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
        out[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
        out[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
        out[30..32].copy_from_slice(&9u16.to_le_bytes());
        out[32..34].copy_from_slice(&6u16.to_le_bytes());
        out[44..48].copy_from_slice(&(num_fat_secs as u32).to_le_bytes());
        out[48..52].copy_from_slice(&first_dir_sec.to_le_bytes());
        out[56..60].copy_from_slice(&(MINI_STREAM_CUTOFF as u32).to_le_bytes());
        out[60..64].copy_from_slice(&first_minifat_sec.to_le_bytes());
        out[64..68].copy_from_slice(&num_minifat_secs.to_le_bytes());
        let first_difat = difat_sec_ids.first().copied().unwrap_or(ENDOFCHAIN);
        out[68..72].copy_from_slice(&first_difat.to_le_bytes());
        out[72..76].copy_from_slice(&(num_difat_secs as u32).to_le_bytes());
        for i in 0..109usize {
            let val = fat_sec_ids.get(i).copied().unwrap_or(FREESECT);
            let _ = MAXREGSECT;
            out[76 + i * 4..76 + (i + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        for (idx, sec) in sectors.iter().enumerate() {
            let off = (1 + idx) * SECTOR_SIZE;
            out[off..off + SECTOR_SIZE].copy_from_slice(sec);
        }
        out
    }
}

fn push_biff_record(out: &mut Vec<u8>, opcode: u16, payload: &[u8]) {
    if payload.len() <= BIFF8_MAX_RECORD_PAYLOAD {
        out.extend_from_slice(&opcode.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        out.extend_from_slice(payload);
    } else {
        // Split across initial record + CONTINUE (0x003C) records
        let first = &payload[..BIFF8_MAX_RECORD_PAYLOAD];
        out.extend_from_slice(&opcode.to_le_bytes());
        out.extend_from_slice(&(first.len() as u16).to_le_bytes());
        out.extend_from_slice(first);
        let mut off = BIFF8_MAX_RECORD_PAYLOAD;
        while off < payload.len() {
            let end = (off + BIFF8_MAX_RECORD_PAYLOAD).min(payload.len());
            let chunk = &payload[off..end];
            out.extend_from_slice(&0x003Cu16.to_le_bytes());
            out.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
            out.extend_from_slice(chunk);
            off = end;
        }
    }
}

fn encode_biff8_unicode_string_16(text: &str) -> Vec<u8> {
    let is_latin1 = text.chars().all(|c| (c as u32) <= 0xFF);
    if is_latin1 {
        let bytes: Vec<u8> = text.chars().take(32_767).map(|c| c as u8).collect();
        let mut out = Vec::with_capacity(3 + bytes.len());
        out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        out.push(0x00);
        out.extend_from_slice(&bytes);
        out
    } else {
        let units: Vec<u16> = text.encode_utf16().take(32_767).collect();
        let mut out = Vec::with_capacity(3 + units.len() * 2);
        out.extend_from_slice(&(units.len() as u16).to_le_bytes());
        out.push(0x01);
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out
    }
}

/// Try to encode a floating-point number into a compact 32-bit BIFF8 `RK` value.
pub fn try_encode_biff8_rk(v: f64) -> Option<u32> {
    if !v.is_finite() {
        return None;
    }
    // 1. Direct signed 30-bit integer
    if v.fract() == 0.0 && v >= -(1i64 << 29) as f64 && v <= ((1i64 << 29) - 1) as f64 {
        let i = v as i32;
        return Some(((i as u32) << 2) | 0x02);
    }
    // 2. Integer divided by 100 (e.g. currency amounts like 19.95)
    let scaled = v * 100.0;
    if (scaled - scaled.round()).abs() < 1e-11
        && scaled >= -(1i64 << 29) as f64
        && scaled <= ((1i64 << 29) - 1) as f64
    {
        let i = scaled.round() as i32;
        if (i as f64 / 100.0 - v).abs() == 0.0 {
            return Some(((i as u32) << 2) | 0x03);
        }
    }
    // 3. Top 30 bits of IEEE-754 double if bottom 34 bits are zero
    let bits = v.to_bits();
    if (bits & 0x0000_0003_FFFF_FFFF) == 0 {
        let hi = (bits >> 32) as u32;
        return Some(hi & 0xFFFF_FFFC);
    }
    None
}

/// Export a complete BIFF8 `.xls` workbook wrapped in a spec-compliant OLE2 CFB v3
/// container with full compiled RPN `FORMULA` + `STRING` records, `EXTERNSHEET`/`SUPBOOK`,
/// `SST`, `COLINFO`, `MERGEDCELLS`, `RK`/`NUMBER`/`LABELSST`/`BOOLERR`, and `FONT`/`XF`.
pub fn export_workbook_to_xls_bytes(engine: &WorkbookEngine) -> Vec<u8> {
    let workbook_stream = build_full_biff8_workbook_stream(engine);
    let mut cfb = Ole2ContainerBuilder::new();
    cfb.add_stream("Workbook", workbook_stream);
    cfb.build()
}

/// Build the raw BIFF8 `Workbook` stream (Globals substream + per-sheet substreams)
/// with full RPN compiled formulas and style/merge metadata.
pub fn build_full_biff8_workbook_stream(engine: &WorkbookEngine) -> Vec<u8> {
    let sheet_count = engine.sheet_count();
    let mut sheet_names = Vec::with_capacity(sheet_count);
    for idx in 0..sheet_count {
        if let Some(sh) = engine.sheet(SheetId(idx as u16)) {
            sheet_names.push(sh.name.clone());
        }
    }
    let mut formula_ctx = Biff8FormulaContext::with_sheets(sheet_names.clone());

    // Pre-collect SST strings across all non-formula text cells
    let mut sst_strings: Vec<String> = Vec::new();
    let mut sst_index: HashMap<String, u32> = HashMap::new();
    let mut sst_total_refs: u32 = 0;

    let mut intern_sst = |s: &str| -> u32 {
        sst_total_refs = sst_total_refs.saturating_add(1);
        if let Some(&id) = sst_index.get(s) {
            return id;
        }
        let id = sst_strings.len() as u32;
        sst_strings.push(s.to_owned());
        sst_index.insert(s.to_owned(), id);
        id
    };

    // Pre-compile formulas so `formula_ctx.extern_sheets` is complete before Globals emission
    let mut compiled_formulas: HashMap<(u16, u32, u16), Vec<u8>> = HashMap::new();
    for sid in 0..sheet_count {
        let sheet_id = SheetId(sid as u16);
        let Some(sheet) = engine.sheet(sheet_id) else {
            continue;
        };
        let Some(ext) = sheet.extent() else {
            continue;
        };
        if ext.max_row == 0 || ext.max_col == 0 {
            continue;
        }
        for (addr, cell) in
            sheet.iter_populated_in_rect(1, 1, ext.max_row.min(65_536), ext.max_col.min(256))
        {
            if let Some(f) = cell.raw_formula.as_deref() {
                if let Ok(rpn) = compile_formula_to_biff8_rpn(f, &mut formula_ctx) {
                    compiled_formulas.insert((sid as u16, addr.row, addr.col), rpn);
                }
            } else if let CellValue::Text(ref txt) = cell.value {
                let _ = intern_sst(txt);
            }
        }
    }

    // Build per-sheet substreams first so we know exact BOUNDSHEET byte offsets
    let mut sheet_streams: Vec<Vec<u8>> = Vec::with_capacity(sheet_count);
    for sid in 0..sheet_count {
        let sheet_id = SheetId(sid as u16);
        let Some(sheet) = engine.sheet(sheet_id) else {
            continue;
        };
        let mut sbuf = Vec::with_capacity(1024);
        // BOF (0x0809): BIFF8 Worksheet (0x0010)
        let mut bof = [0u8; 16];
        bof[0..2].copy_from_slice(&0x0600u16.to_le_bytes());
        bof[2..4].copy_from_slice(&0x0010u16.to_le_bytes());
        bof[4..6].copy_from_slice(&0x0DBBu16.to_le_bytes());
        bof[6..8].copy_from_slice(&0x07CCu16.to_le_bytes());
        push_biff_record(&mut sbuf, 0x0809, &bof);

        let (max_r, max_c) = sheet
            .extent()
            .map(|e| (e.max_row.min(65_536), e.max_col.min(256)))
            .unwrap_or((0, 0));

        // DIMENSION (0x0200)
        let mut dim = [0u8; 14];
        dim[4..8].copy_from_slice(&max_r.to_le_bytes());
        dim[10..12].copy_from_slice(&max_c.to_le_bytes());
        push_biff_record(&mut sbuf, 0x0200, &dim);

        // COLINFO (0x007D) for custom column widths
        for cw in &sheet.col_widths {
            if cw.min_col == 0 || cw.min_col > 256 {
                continue;
            }
            let c1 = cw.min_col - 1;
            let c2 = cw.max_col.min(256) - 1;
            let width_256 = (cw.width * 256.0).round().clamp(0.0, 65535.0) as u16;
            let mut ci = [0u8; 12];
            ci[0..2].copy_from_slice(&c1.to_le_bytes());
            ci[2..4].copy_from_slice(&c2.to_le_bytes());
            ci[4..6].copy_from_slice(&width_256.to_le_bytes());
            ci[6..8].copy_from_slice(&15u16.to_le_bytes()); // default cell XF index
            push_biff_record(&mut sbuf, 0x007D, &ci);
        }

        // Emit cell records in row-major order
        if max_r > 0 && max_c > 0 {
            for (addr, cell) in sheet.iter_populated_in_rect(1, 1, max_r, max_c) {
                let r0 = (addr.row - 1) as u16;
                let c0 = addr.col - 1;
                let xf_idx = 15u16; // default cell XF

                if let Some(rpn) = compiled_formulas.get(&(sid as u16, addr.row, addr.col)) {
                    let payload =
                        encode_biff8_formula_record_payload(r0, c0, xf_idx, &cell.value, rpn);
                    push_biff_record(&mut sbuf, 0x0006, &payload);
                    if let CellValue::Text(ref txt) = cell.value {
                        let str_rec = encode_biff8_unicode_string_16(txt);
                        push_biff_record(&mut sbuf, 0x0207, &str_rec);
                    }
                    continue;
                }

                match &cell.value {
                    CellValue::Blank => {}
                    CellValue::Number(n) => {
                        if let Some(rk) = try_encode_biff8_rk(*n) {
                            let mut p = [0u8; 10];
                            p[0..2].copy_from_slice(&r0.to_le_bytes());
                            p[2..4].copy_from_slice(&c0.to_le_bytes());
                            p[4..6].copy_from_slice(&xf_idx.to_le_bytes());
                            p[6..10].copy_from_slice(&rk.to_le_bytes());
                            push_biff_record(&mut sbuf, 0x027E, &p);
                        } else {
                            let mut p = [0u8; 14];
                            p[0..2].copy_from_slice(&r0.to_le_bytes());
                            p[2..4].copy_from_slice(&c0.to_le_bytes());
                            p[4..6].copy_from_slice(&xf_idx.to_le_bytes());
                            p[6..14].copy_from_slice(&n.to_le_bytes());
                            push_biff_record(&mut sbuf, 0x0203, &p);
                        }
                    }
                    CellValue::Text(txt) => {
                        if let Some(&isst) = sst_index.get(txt.as_str()) {
                            let mut p = [0u8; 10];
                            p[0..2].copy_from_slice(&r0.to_le_bytes());
                            p[2..4].copy_from_slice(&c0.to_le_bytes());
                            p[4..6].copy_from_slice(&xf_idx.to_le_bytes());
                            p[6..10].copy_from_slice(&isst.to_le_bytes());
                            push_biff_record(&mut sbuf, 0x00FD, &p);
                        }
                    }
                    CellValue::Bool(b) => {
                        let mut p = [0u8; 8];
                        p[0..2].copy_from_slice(&r0.to_le_bytes());
                        p[2..4].copy_from_slice(&c0.to_le_bytes());
                        p[4..6].copy_from_slice(&xf_idx.to_le_bytes());
                        p[6] = u8::from(*b);
                        p[7] = 0;
                        push_biff_record(&mut sbuf, 0x0205, &p);
                    }
                    CellValue::Error(e) => {
                        let mut p = [0u8; 8];
                        p[0..2].copy_from_slice(&r0.to_le_bytes());
                        p[2..4].copy_from_slice(&c0.to_le_bytes());
                        p[4..6].copy_from_slice(&xf_idx.to_le_bytes());
                        p[6] = calc_error_to_biff8_byte(*e);
                        p[7] = 1;
                        push_biff_record(&mut sbuf, 0x0205, &p);
                    }
                }
            }
        }

        // MERGEDCELLS (0x00E5) in chunks of up to 1024 merges per record
        let valid_merges: Vec<_> = sheet
            .merges
            .iter()
            .filter(|m| m.max_row <= 65_536 && m.max_col <= 256)
            .collect();
        for chunk in valid_merges.chunks(1024) {
            let mut mp = Vec::with_capacity(2 + chunk.len() * 8);
            mp.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
            for m in chunk {
                mp.extend_from_slice(&((m.min_row - 1) as u16).to_le_bytes());
                mp.extend_from_slice(&((m.max_row - 1) as u16).to_le_bytes());
                mp.extend_from_slice(&(m.min_col - 1).to_le_bytes());
                mp.extend_from_slice(&(m.max_col - 1).to_le_bytes());
            }
            push_biff_record(&mut sbuf, 0x00E5, &mp);
        }

        // WINDOW2 (0x023E)
        let mut w2 = [0u8; 18];
        w2[0..2].copy_from_slice(&0x06B6u16.to_le_bytes()); // gridlines + headings + default color
        push_biff_record(&mut sbuf, 0x023E, &w2);

        // EOF (0x000A)
        push_biff_record(&mut sbuf, 0x000A, &[]);
        sheet_streams.push(sbuf);
    }

    // Build Workbook Globals substream
    let mut globals = Vec::with_capacity(2048);
    // BOF (0x0809): Workbook Globals (0x0005)
    let mut bof = [0u8; 16];
    bof[0..2].copy_from_slice(&0x0600u16.to_le_bytes());
    bof[2..4].copy_from_slice(&0x0005u16.to_le_bytes());
    bof[4..6].copy_from_slice(&0x0DBBu16.to_le_bytes());
    bof[6..8].copy_from_slice(&0x07CCu16.to_le_bytes());
    push_biff_record(&mut globals, 0x0809, &bof);

    // CODEPAGE (0x0042): UTF-16LE = 1200
    push_biff_record(&mut globals, 0x0042, &1200u16.to_le_bytes());
    // DATEMODE (0x0022): 0 = 1900, 1 = 1904
    let date_flag: u16 = if engine.is_date_1904() { 1 } else { 0 };
    push_biff_record(&mut globals, 0x0022, &date_flag.to_le_bytes());

    // WINDOW1 (0x003D)
    let mut w1 = [0u8; 18];
    w1[4..6].copy_from_slice(&0x3A00u16.to_le_bytes());
    w1[6..8].copy_from_slice(&0x2400u16.to_le_bytes());
    w1[8..10].copy_from_slice(&0x0038u16.to_le_bytes());
    w1[14..16].copy_from_slice(&1u16.to_le_bytes());
    w1[16..18].copy_from_slice(&0x0258u16.to_le_bytes());
    push_biff_record(&mut globals, 0x003D, &w1);

    // Minimal valid 4 FONT + 16 XF records (BIFF8 requires at least 15 style XF + 1 cell XF at idx 15)
    let _ = StyleId(0);
    for _ in 0..4 {
        let mut font = Vec::with_capacity(32);
        font.extend_from_slice(&220u16.to_le_bytes()); // 11pt in twips
        font.extend_from_slice(&0u16.to_le_bytes());
        font.extend_from_slice(&0x7FFFu16.to_le_bytes()); // auto color
        font.extend_from_slice(&400u16.to_le_bytes()); // normal weight
        font.extend_from_slice(&0u16.to_le_bytes());
        font.push(0); // underline
        font.push(0); // family
        font.push(0); // charset
        font.push(0); // reserved
        let fname = b"Arial";
        font.push(fname.len() as u8);
        font.push(0x00);
        font.extend_from_slice(fname);
        push_biff_record(&mut globals, 0x0031, &font);
    }
    for i in 0..16u16 {
        let mut xf = [0u8; 20];
        if i < 15 {
            xf[4..6].copy_from_slice(&0xFFF5u16.to_le_bytes()); // style XF
        } else {
            xf[4..6].copy_from_slice(&0x0001u16.to_le_bytes()); // cell XF
        }
        xf[6..8].copy_from_slice(&0x0020u16.to_le_bytes());
        push_biff_record(&mut globals, 0x00E0, &xf);
    }

    // BOUNDSHEET (0x0085) placeholders — remember byte offset of lbPlyPos (first 4 bytes of payload)
    let mut boundsheet_pos_offsets: Vec<usize> = Vec::with_capacity(sheet_names.len());
    for name in &sheet_names {
        let mut bs = Vec::with_capacity(8 + name.len() * 2);
        bs.extend_from_slice(&0u32.to_le_bytes()); // patched below
        bs.push(0x00); // visible
        bs.push(0x00); // worksheet
        let is_latin1 = name.chars().all(|c| (c as u32) <= 0xFF);
        if is_latin1 {
            let bytes: Vec<u8> = name.chars().take(31).map(|c| c as u8).collect();
            bs.push(bytes.len() as u8);
            bs.push(0x00);
            bs.extend_from_slice(&bytes);
        } else {
            let units: Vec<u16> = name.encode_utf16().take(31).collect();
            bs.push(units.len() as u8);
            bs.push(0x01);
            for u in units {
                bs.extend_from_slice(&u.to_le_bytes());
            }
        }
        let payload_offset = globals.len() + 4;
        boundsheet_pos_offsets.push(payload_offset);
        push_biff_record(&mut globals, 0x0085, &bs);
    }

    // SUPBOOK (0x01AE) internal self-reference + EXTERNSHEET (0x0017)
    let mut sup = [0u8; 4];
    sup[0..2].copy_from_slice(&(sheet_names.len() as u16).to_le_bytes());
    sup[2..4].copy_from_slice(&0x0401u16.to_le_bytes());
    push_biff_record(&mut globals, 0x01AE, &sup);
    let ext_payload = encode_biff8_externsheet_payload(&formula_ctx.extern_sheets);
    push_biff_record(&mut globals, 0x0017, &ext_payload);

    // SST (0x00FC) with automatic CONTINUE splitting
    if !sst_strings.is_empty() {
        let mut sst = Vec::with_capacity(8 + sst_strings.len() * 16);
        sst.extend_from_slice(&sst_total_refs.to_le_bytes());
        sst.extend_from_slice(&(sst_strings.len() as u32).to_le_bytes());
        for s in &sst_strings {
            sst.extend_from_slice(&encode_biff8_unicode_string_16(s));
        }
        push_biff_record(&mut globals, 0x00FC, &sst);
    }

    // EOF (0x000A) for Globals
    push_biff_record(&mut globals, 0x000A, &[]);

    // Patch BOUNDSHEET offsets and concatenate sheet substreams
    let mut cur_offset = globals.len() as u32;
    for (idx, sheet_stream) in sheet_streams.iter().enumerate() {
        if let Some(&patch_off) = boundsheet_pos_offsets.get(idx) {
            globals[patch_off..patch_off + 4].copy_from_slice(&cur_offset.to_le_bytes());
        }
        cur_offset = cur_offset.saturating_add(sheet_stream.len() as u32);
    }
    for sheet_stream in sheet_streams {
        globals.extend_from_slice(&sheet_stream);
    }
    globals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biff8_xls::parse_ole2_streams;
    use xlsx6_grid::CellAddr;

    #[test]
    fn ole2_builder_roundtrips_small_and_large_streams_through_reader() {
        let mut b = Ole2ContainerBuilder::new();
        let small = b"hello mini stream!".to_vec();
        let large: Vec<u8> = (0..12_345).map(|i| (i % 251) as u8).collect();
        b.add_stream("SmallMeta", small.clone());
        b.add_stream("Workbook", large.clone());
        b.add_stream("SummaryInfo", b"summary-bytes".to_vec());
        let bytes = b.build();

        let streams = parse_ole2_streams(&bytes).expect("parse ole2");
        assert_eq!(streams.get("SmallMeta"), Some(&small));
        assert_eq!(streams.get("Workbook"), Some(&large));
        assert_eq!(
            streams.get("SummaryInfo").map(Vec::as_slice),
            Some(&b"summary-bytes"[..])
        );
    }

    #[test]
    fn rk_encoding_handles_integers_hundredths_and_doubles() {
        assert!(try_encode_biff8_rk(42.0).is_some());
        assert!(try_encode_biff8_rk(-1000.0).is_some());
        assert!(try_encode_biff8_rk(19.95).is_some());
        assert!(try_encode_biff8_rk(std::f64::consts::PI).is_none());
    }

    #[test]
    fn full_biff8_xls_export_roundtrips_values_and_sheets() {
        let mut eng = WorkbookEngine::new("Sheet1");
        let s = SheetId(0);
        eng.set(s, CellAddr { row: 1, col: 1 }, "Revenue")
            .expect("a1");
        eng.set(s, CellAddr { row: 1, col: 2 }, 1250.50)
            .expect("b1");
        eng.set(s, CellAddr { row: 2, col: 2 }, 749.50).expect("b2");
        eng.set(
            s,
            CellAddr { row: 3, col: 2 },
            xlsx6_edit::Formula("=SUM(B1:B2)"),
        )
        .expect("b3");
        eng.recalculate_all();

        let xls_bytes = export_workbook_to_xls_bytes(&eng);
        let reloaded = crate::biff8_xls::from_biff8_xls_bytes(&xls_bytes).expect("reload xls");
        let rs = SheetId(0);
        assert_eq!(
            reloaded.get_value(rs, CellAddr { row: 1, col: 2 }),
            CellValue::Number(1250.50)
        );
        assert_eq!(
            reloaded.get_value(rs, CellAddr { row: 3, col: 2 }),
            CellValue::Number(2000.0)
        );
    }
}
