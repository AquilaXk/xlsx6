#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashSet};

use xlsx6_grid::{
    CalcError, CellAddr, CellValue, SparseSheet, StoredCell, StyleId, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};
use xlsx6_ooxml::OoxmlError;

use xlsx6_edit::{EngineError, WorkbookEngine};

const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const MAX_OLE2_STREAM_BYTES: usize = 64 * 1024 * 1024;

/// Office Cryptography (`MS-OFFCRYPTO`) encryption scheme identified in an OLE2 container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OffcryptoScheme {
    StandardRc4OrAes,
    AgileXml,
    Extensible,
    Unknown(u32),
}

/// Metadata parsed from an OLE2 `EncryptionInfo` and `EncryptedPackage` stream pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffcryptoEncryptionSummary {
    pub scheme: OffcryptoScheme,
    pub version_major: u16,
    pub version_minor: u16,
    pub cipher_algorithm: Option<String>,
    pub hash_algorithm: Option<String>,
    pub spin_count: Option<u32>,
    pub encrypted_package_size: usize,
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let sl = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let sl = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

fn read_f64_le(buf: &[u8], off: usize) -> Option<f64> {
    let sl = buf.get(off..off + 8)?;
    Some(f64::from_le_bytes([
        sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7],
    ]))
}

/// Parses an OLE2 Compound File Binary container into a map of stream names to raw byte payloads.
pub fn parse_ole2_streams(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, EngineError> {
    if bytes.len() < 512 || bytes[0..8] != OLE2_MAGIC {
        return Err(EngineError::Ooxml(OoxmlError::MalformedXml(
            "missing OLE2 Compound File header magic",
        )));
    }
    let sector_shift = read_u16_le(bytes, 30).unwrap_or(9) as u32;
    if !(9..=12).contains(&sector_shift) {
        return Err(EngineError::Ooxml(OoxmlError::MalformedXml(
            "invalid OLE2 sector shift",
        )));
    }
    let sector_size = 1usize << sector_shift;
    let mini_shift = read_u16_le(bytes, 32).unwrap_or(6) as u32;
    if !(4..=sector_shift).contains(&mini_shift) {
        return Err(EngineError::Ooxml(OoxmlError::MalformedXml(
            "invalid OLE2 mini-sector shift",
        )));
    }
    let mini_sector_size = 1usize << mini_shift;
    let first_dir_sec = read_u32_le(bytes, 48).unwrap_or(ENDOFCHAIN);
    let mini_cutoff = read_u32_le(bytes, 56).unwrap_or(4096) as usize;
    let first_minifat_sec = read_u32_le(bytes, 60).unwrap_or(ENDOFCHAIN);
    let num_minifat_secs = read_u32_le(bytes, 64).unwrap_or(0) as usize;
    let first_difat_sec = read_u32_le(bytes, 68).unwrap_or(ENDOFCHAIN);
    let num_difat_secs = read_u32_le(bytes, 72).unwrap_or(0) as usize;

    let sector_offset = |sec_id: u32| -> Option<usize> {
        let idx = (sec_id as usize).checked_add(1)?;
        let off = idx.checked_mul(sector_size)?;
        if off.checked_add(sector_size)? <= bytes.len() {
            Some(off)
        } else {
            None
        }
    };

    // Collect DIFAT -> FAT sector IDs
    let mut fat_sec_ids: Vec<u32> = Vec::new();
    for k in 0..109usize {
        if let Some(sid) = read_u32_le(bytes, 76 + k * 4) {
            if sid != FREESECT && sid != ENDOFCHAIN {
                fat_sec_ids.push(sid);
            }
        }
    }
    let mut difat_cur = first_difat_sec;
    let mut difat_visited = HashSet::new();
    for _ in 0..num_difat_secs.min(4096) {
        if difat_cur == ENDOFCHAIN || difat_cur == FREESECT || !difat_visited.insert(difat_cur) {
            break;
        }
        let off = match sector_offset(difat_cur) {
            Some(o) => o,
            None => break,
        };
        let entries_per_sec = sector_size / 4;
        for j in 0..entries_per_sec.saturating_sub(1) {
            if let Some(sid) = read_u32_le(bytes, off + j * 4) {
                if sid != FREESECT && sid != ENDOFCHAIN {
                    fat_sec_ids.push(sid);
                }
            }
        }
        difat_cur = read_u32_le(bytes, off + (entries_per_sec - 1) * 4).unwrap_or(ENDOFCHAIN);
    }

    let mut fat: Vec<u32> = Vec::new();
    for fsid in fat_sec_ids {
        if let Some(off) = sector_offset(fsid) {
            for j in 0..(sector_size / 4) {
                fat.push(read_u32_le(bytes, off + j * 4).unwrap_or(FREESECT));
            }
        }
    }

    let read_chain = |start_sec: u32, max_len: Option<usize>| -> Result<Vec<u8>, EngineError> {
        if start_sec == ENDOFCHAIN || start_sec == FREESECT {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut cur = start_sec;
        let mut seen = HashSet::new();
        while cur != ENDOFCHAIN && cur != FREESECT {
            if !seen.insert(cur) {
                return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
                    "OLE2 FAT sector cycle detected",
                )));
            }
            let off = sector_offset(cur).ok_or(EngineError::Ooxml(OoxmlError::MalformedXml(
                "OLE2 sector out of file bounds",
            )))?;
            out.extend_from_slice(&bytes[off..off + sector_size]);
            if out.len() > MAX_OLE2_STREAM_BYTES {
                return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
                    "OLE2 stream exceeds size ceiling",
                )));
            }
            if let Some(lim) = max_len {
                if out.len() >= lim {
                    out.truncate(lim);
                    return Ok(out);
                }
            }
            cur = fat.get(cur as usize).copied().unwrap_or(ENDOFCHAIN);
        }
        if let Some(lim) = max_len {
            if out.len() > lim {
                out.truncate(lim);
            }
        }
        Ok(out)
    };

    let dir_bytes = read_chain(first_dir_sec, None)?;
    if dir_bytes.len() < 128 {
        return Err(EngineError::Ooxml(OoxmlError::MalformedXml(
            "empty OLE2 directory stream",
        )));
    }

    // MiniFAT & Root entry mini-stream container
    let mut minifat: Vec<u32> = Vec::new();
    if first_minifat_sec != ENDOFCHAIN && first_minifat_sec != FREESECT && num_minifat_secs > 0 {
        let mf_bytes = read_chain(first_minifat_sec, Some(num_minifat_secs * sector_size))?;
        for j in 0..(mf_bytes.len() / 4) {
            minifat.push(read_u32_le(&mf_bytes, j * 4).unwrap_or(FREESECT));
        }
    }

    let root_start = read_u32_le(&dir_bytes, 116).unwrap_or(ENDOFCHAIN);
    let root_size = read_u32_le(&dir_bytes, 120).unwrap_or(0) as usize;
    let mini_stream = if root_start != ENDOFCHAIN && root_start != FREESECT && root_size > 0 {
        read_chain(root_start, Some(root_size))?
    } else {
        Vec::new()
    };

    let read_mini_chain = |start_msec: u32, size: usize| -> Result<Vec<u8>, EngineError> {
        let mut out = Vec::with_capacity(size);
        let mut cur = start_msec;
        let mut seen = HashSet::new();
        while cur != ENDOFCHAIN && cur != FREESECT && out.len() < size {
            if !seen.insert(cur) {
                return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
                    "OLE2 MiniFAT cycle detected",
                )));
            }
            let off = (cur as usize).saturating_mul(mini_sector_size);
            if off + mini_sector_size > mini_stream.len() {
                break;
            }
            let take = (size - out.len()).min(mini_sector_size);
            out.extend_from_slice(&mini_stream[off..off + take]);
            cur = minifat.get(cur as usize).copied().unwrap_or(ENDOFCHAIN);
        }
        Ok(out)
    };

    let mut streams = BTreeMap::new();
    for entry_idx in 0..(dir_bytes.len() / 128) {
        let base = entry_idx * 128;
        let name_cb = read_u16_le(&dir_bytes, base + 64).unwrap_or(0) as usize;
        let obj_type = dir_bytes[base + 66];
        if obj_type != 2 || !(2..=64).contains(&name_cb) {
            continue;
        }
        let u16_cnt = (name_cb / 2).saturating_sub(1);
        let mut utf16 = Vec::with_capacity(u16_cnt);
        for k in 0..u16_cnt {
            if let Some(cu) = read_u16_le(&dir_bytes, base + k * 2) {
                if cu == 0 {
                    break;
                }
                utf16.push(cu);
            }
        }
        let name = String::from_utf16_lossy(&utf16);
        let start_sec = read_u32_le(&dir_bytes, base + 116).unwrap_or(ENDOFCHAIN);
        let stream_size = read_u32_le(&dir_bytes, base + 120).unwrap_or(0) as usize;
        if stream_size > MAX_OLE2_STREAM_BYTES {
            return Err(EngineError::Ooxml(OoxmlError::SecurityLimitExceeded(
                "OLE2 directory entry size exceeds limit",
            )));
        }
        let data = if stream_size < mini_cutoff && !mini_stream.is_empty() {
            read_mini_chain(start_sec, stream_size)?
        } else {
            read_chain(start_sec, Some(stream_size))?
        };
        streams.insert(name, data);
    }

    Ok(streams)
}

/// Inspects an OLE2 container for `MS-OFFCRYPTO` encryption metadata, returning `None` if unencrypted.
pub fn inspect_ole2_offcrypto(
    bytes: &[u8],
) -> Result<Option<OffcryptoEncryptionSummary>, EngineError> {
    if bytes.len() < 512 || bytes[0..8] != OLE2_MAGIC {
        return Ok(None);
    }
    let streams = parse_ole2_streams(bytes)?;
    let enc_info = match streams.get("EncryptionInfo") {
        Some(v) if v.len() >= 8 => v,
        _ => return Ok(None),
    };
    let enc_pkg_len = streams
        .get("EncryptedPackage")
        .map(|v| v.len())
        .unwrap_or(0);
    let major = read_u16_le(enc_info, 0).unwrap_or(0);
    let minor = read_u16_le(enc_info, 2).unwrap_or(0);

    if major == 4 && minor == 4 {
        let xml = std::str::from_utf8(&enc_info[8..]).unwrap_or("");
        let extract = |attr: &str| -> Option<String> {
            let pat = format!("{}=\"", attr);
            let st = xml.find(&pat)? + pat.len();
            let en = xml[st..].find('"')? + st;
            Some(xml[st..en].to_owned())
        };
        let spin = extract("spinCount").and_then(|s| s.parse::<u32>().ok());
        return Ok(Some(OffcryptoEncryptionSummary {
            scheme: OffcryptoScheme::AgileXml,
            version_major: major,
            version_minor: minor,
            cipher_algorithm: extract("cipherAlgorithm"),
            hash_algorithm: extract("hashAlgorithm"),
            spin_count: spin,
            encrypted_package_size: enc_pkg_len,
        }));
    }

    let scheme = if (2..=4).contains(&major) && minor == 2 {
        OffcryptoScheme::StandardRc4OrAes
    } else if (3..=4).contains(&major) && minor == 3 {
        OffcryptoScheme::Extensible
    } else {
        OffcryptoScheme::Unknown(((major as u32) << 16) | (minor as u32))
    };
    Ok(Some(OffcryptoEncryptionSummary {
        scheme,
        version_major: major,
        version_minor: minor,
        cipher_algorithm: None,
        hash_algorithm: None,
        spin_count: None,
        encrypted_package_size: enc_pkg_len,
    }))
}

fn decode_biff8_rk(rk: u32) -> f64 {
    let div100 = (rk & 0x01) != 0;
    let is_int = (rk & 0x02) != 0;
    let mut val = if is_int {
        ((rk as i32) >> 2) as f64
    } else {
        let bits = ((rk & 0xFFFF_FFFC) as u64) << 32;
        f64::from_bits(bits)
    };
    if div100 {
        val /= 100.0;
    }
    val
}

fn read_biff8_unicode_str(buf: &[u8], mut pos: usize, char_len: usize) -> Option<(String, usize)> {
    let flags = *buf.get(pos)?;
    pos += 1;
    let is_utf16 = (flags & 0x01) != 0;
    let has_rich = (flags & 0x08) != 0;
    let has_ext = (flags & 0x04) != 0;

    let rich_runs = if has_rich {
        let r = read_u16_le(buf, pos)? as usize;
        pos += 2;
        r
    } else {
        0
    };
    let ext_bytes = if has_ext {
        let e = read_u32_le(buf, pos)? as usize;
        pos += 4;
        e
    } else {
        0
    };

    let text = if is_utf16 {
        let byte_len = char_len.checked_mul(2)?;
        let slice = buf.get(pos..pos + byte_len)?;
        let mut u16s = Vec::with_capacity(char_len);
        for k in 0..char_len {
            u16s.push(u16::from_le_bytes([slice[k * 2], slice[k * 2 + 1]]));
        }
        pos += byte_len;
        String::from_utf16_lossy(&u16s)
    } else {
        let slice = buf.get(pos..pos + char_len)?;
        pos += char_len;
        slice.iter().map(|&b| b as char).collect()
    };

    pos = pos.saturating_add(rich_runs.saturating_mul(4));
    pos = pos.saturating_add(ext_bytes);
    Some((text, pos.min(buf.len())))
}

/// Decodes a legacy Excel 97-2003 BIFF8 `.xls` workbook stream inside an OLE2 container.
/// Rejects MS-OFFCRYPTO encrypted containers Fail-Closed with `OoxmlError::EncryptedOle2Container`.
pub fn from_biff8_xls_bytes(bytes: &[u8]) -> Result<WorkbookEngine, EngineError> {
    if inspect_ole2_offcrypto(bytes)?.is_some() {
        return Err(EngineError::Ooxml(OoxmlError::EncryptedOle2Container));
    }
    let streams = parse_ole2_streams(bytes)?;
    let wb_stream = streams
        .get("Workbook")
        .or_else(|| streams.get("Book"))
        .or_else(|| {
            streams
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("workbook") || k.eq_ignore_ascii_case("book"))
                .map(|(_, v)| v)
        })
        .ok_or(EngineError::Ooxml(OoxmlError::InvalidZipContainer(
            "missing BIFF8 Workbook stream",
        )))?;

    parse_biff8_workbook_stream(wb_stream)
}

/// Exports all sheets' values into a clean, self-contained OLE2 + BIFF8 `.xls` binary container
/// (`Workbook` stream with `BOF`, `BOUNDSHEET`, `SST`, `NUMBER`, `LABELSST`, `BOOLERR`, `EOF`).
pub fn to_biff8_xls_bytes(eng: &WorkbookEngine) -> Vec<u8> {
    let wb_stream = encode_biff8_workbook_stream(eng.sheets_slice());
    wrap_single_stream_ole2("Workbook", &wb_stream)
}

fn parse_biff8_workbook_stream(stream: &[u8]) -> Result<WorkbookEngine, EngineError> {
    let mut pos = 0usize;
    let mut sheet_names: Vec<String> = Vec::new();
    let mut sst: Vec<String> = Vec::new();
    let mut sheets: Vec<SparseSheet> = Vec::new();
    let mut bof_depth = 0usize;
    let mut cur_sheet_idx: Option<usize> = None;

    while pos + 4 <= stream.len() {
        let rec_id = read_u16_le(stream, pos).unwrap_or(0);
        let rec_len = read_u16_le(stream, pos + 2).unwrap_or(0) as usize;
        pos += 4;
        if pos + rec_len > stream.len() {
            break;
        }
        let rec = &stream[pos..pos + rec_len];
        pos += rec_len;

        match rec_id {
            0x0809 => {
                // BOF
                let substream_type = read_u16_le(rec, 2).unwrap_or(0);
                bof_depth += 1;
                if substream_type == 0x0010 {
                    let idx = sheets.len();
                    let sname = sheet_names
                        .get(idx)
                        .cloned()
                        .unwrap_or_else(|| format!("Sheet{}", idx + 1));
                    sheets.push(SparseSheet::new(sname));
                    cur_sheet_idx = Some(idx);
                } else {
                    cur_sheet_idx = None;
                }
            }
            0x000A => {
                // EOF
                bof_depth = bof_depth.saturating_sub(1);
                cur_sheet_idx = None;
                let _ = bof_depth;
            }
            0x0085 => {
                // BOUNDSHEET: 4B lbPlyPos + 1B vis + 1B dt + 1B cch + unicode string
                if rec.len() >= 8 {
                    let cch = rec[6] as usize;
                    if let Some((name, _)) = read_biff8_unicode_str(rec, 7, cch) {
                        sheet_names.push(name);
                    }
                }
            }
            0x00FC => {
                // SST: 4B cstTotal + 4B cstUnique + strings (with basic CONTINUE coalescing)
                if rec.len() >= 8 {
                    let unique = (read_u32_le(rec, 4).unwrap_or(0) as usize).min(500_000);
                    let mut combined = rec.to_vec();
                    while pos + 4 <= stream.len() && read_u16_le(stream, pos) == Some(0x003C) {
                        let clen = read_u16_le(stream, pos + 2).unwrap_or(0) as usize;
                        if pos + 4 + clen > stream.len() {
                            break;
                        }
                        combined.extend_from_slice(&stream[pos + 4..pos + 4 + clen]);
                        pos += 4 + clen;
                    }
                    let mut sp = 8usize;
                    for _ in 0..unique {
                        let cch = match read_u16_le(&combined, sp) {
                            Some(n) => n as usize,
                            None => break,
                        };
                        sp += 2;
                        match read_biff8_unicode_str(&combined, sp, cch) {
                            Some((s, next_sp)) => {
                                sst.push(s);
                                sp = next_sp;
                            }
                            None => break,
                        }
                    }
                }
            }
            0x0203 => {
                // NUMBER: 2B row + 2B col + 2B xf + 8B f64
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 14) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c = read_u16_le(rec, 2).unwrap_or(0) + 1;
                    if let Some(val) = read_f64_le(rec, 6) {
                        set_biff_val(&mut sheets[si], r, c, CellValue::Number(val));
                    }
                }
            }
            0x027E => {
                // RK: 2B row + 2B col + 2B xf + 4B rk
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 10) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c = read_u16_le(rec, 2).unwrap_or(0) + 1;
                    if let Some(rk) = read_u32_le(rec, 6) {
                        set_biff_val(
                            &mut sheets[si],
                            r,
                            c,
                            CellValue::Number(decode_biff8_rk(rk)),
                        );
                    }
                }
            }
            0x00BD => {
                // MULRK: 2B row + 2B colFirst + N*(2B xf + 4B rk) + 2B colLast
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 6) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c_first = read_u16_le(rec, 2).unwrap_or(0);
                    let items = (rec.len() - 6) / 6;
                    for k in 0..items {
                        if let Some(rk) = read_u32_le(rec, 4 + k * 6 + 2) {
                            let c = c_first.saturating_add(k as u16).saturating_add(1);
                            set_biff_val(
                                &mut sheets[si],
                                r,
                                c,
                                CellValue::Number(decode_biff8_rk(rk)),
                            );
                        }
                    }
                }
            }
            0x00FD => {
                // LABELSST: 2B row + 2B col + 2B xf + 4B isst
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 10) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c = read_u16_le(rec, 2).unwrap_or(0) + 1;
                    let isst = read_u32_le(rec, 6).unwrap_or(0) as usize;
                    if let Some(s) = sst.get(isst) {
                        set_biff_val(&mut sheets[si], r, c, CellValue::Text(s.clone()));
                    }
                }
            }
            0x0204 => {
                // LABEL: 2B row + 2B col + 2B xf + 2B cch + unicode str
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 8) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c = read_u16_le(rec, 2).unwrap_or(0) + 1;
                    let cch = read_u16_le(rec, 6).unwrap_or(0) as usize;
                    if let Some((s, _)) = read_biff8_unicode_str(rec, 8, cch) {
                        set_biff_val(&mut sheets[si], r, c, CellValue::Text(s));
                    }
                }
            }
            0x0205 => {
                // BOOLERR: 2B row + 2B col + 2B xf + 1B val + 1B fError
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 8) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c = read_u16_le(rec, 2).unwrap_or(0) + 1;
                    let b_val = rec[6];
                    let is_err = rec[7] != 0;
                    let cv = if is_err {
                        let ce = match b_val {
                            0x00 => CalcError::Null,
                            0x07 => CalcError::DivZero,
                            0x0F => CalcError::Value,
                            0x17 => CalcError::Ref,
                            0x1D => CalcError::Name,
                            0x24 => CalcError::Num,
                            _ => CalcError::NotAvailable,
                        };
                        CellValue::Error(ce)
                    } else {
                        CellValue::Bool(b_val != 0)
                    };
                    set_biff_val(&mut sheets[si], r, c, cv);
                }
            }
            0x0006 => {
                // FORMULA cached result (bytes 6..14 hold cached IEEE-754 or special marker)
                if let (Some(si), true) = (cur_sheet_idx, rec.len() >= 14) {
                    let r = (read_u16_le(rec, 0).unwrap_or(0) as u32) + 1;
                    let c = read_u16_le(rec, 2).unwrap_or(0) + 1;
                    if rec[12] == 0xFF && rec[13] == 0xFF {
                        match rec[6] {
                            1 => set_biff_val(&mut sheets[si], r, c, CellValue::Bool(rec[8] != 0)),
                            2 => {
                                let ce = match rec[8] {
                                    0x00 => CalcError::Null,
                                    0x07 => CalcError::DivZero,
                                    0x0F => CalcError::Value,
                                    0x17 => CalcError::Ref,
                                    0x1D => CalcError::Name,
                                    0x24 => CalcError::Num,
                                    _ => CalcError::NotAvailable,
                                };
                                set_biff_val(&mut sheets[si], r, c, CellValue::Error(ce));
                            }
                            0 if pos + 4 <= stream.len()
                                && read_u16_le(stream, pos) == Some(0x0207) =>
                            {
                                // Next record is STRING (0x0207)
                                let slen = read_u16_le(stream, pos + 2).unwrap_or(0) as usize;
                                if pos + 4 + slen <= stream.len() && slen >= 3 {
                                    let srec = &stream[pos + 4..pos + 4 + slen];
                                    let cch = read_u16_le(srec, 0).unwrap_or(0) as usize;
                                    if let Some((s, _)) = read_biff8_unicode_str(srec, 2, cch) {
                                        set_biff_val(&mut sheets[si], r, c, CellValue::Text(s));
                                    }
                                    pos += 4 + slen;
                                }
                            }
                            _ => {}
                        }
                    } else if let Some(n) = read_f64_le(rec, 6) {
                        set_biff_val(&mut sheets[si], r, c, CellValue::Number(n));
                    }
                }
            }
            _ => {}
        }
    }

    Ok(WorkbookEngine::from_sparse_sheets(sheets, false))
}

fn set_biff_val(sheet: &mut SparseSheet, r: u32, c: u16, value: CellValue) {
    if (1..=EXCEL_MAX_ROWS).contains(&r) && (1..=EXCEL_MAX_COLS).contains(&c) {
        sheet.set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value,
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }
}

fn write_biff_rec(out: &mut Vec<u8>, id: u16, payload: &[u8]) {
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    out.extend_from_slice(payload);
}

fn encode_biff8_workbook_stream(sheets: &[SparseSheet]) -> Vec<u8> {
    let mut out = Vec::new();
    // Workbook Globals BOF (0x0809, type=0x0005)
    let mut bof_glob = [0u8; 16];
    bof_glob[0..2].copy_from_slice(&0x0600u16.to_le_bytes());
    bof_glob[2..4].copy_from_slice(&0x0005u16.to_le_bytes());
    write_biff_rec(&mut out, 0x0809, &bof_glob);

    // Collect SST strings
    let mut sst_map: BTreeMap<String, u32> = BTreeMap::new();
    let mut sst_list: Vec<String> = Vec::new();
    let mut total_str_refs = 0u32;
    for sh in sheets {
        for (r, cells) in sh.iter_all_rows() {
            if r > 65536 {
                continue;
            }
            for (c, cell) in cells {
                if c > 256 {
                    continue;
                }
                if let CellValue::Text(s) = &cell.value {
                    total_str_refs = total_str_refs.saturating_add(1);
                    if !sst_map.contains_key(s) {
                        let idx = sst_list.len() as u32;
                        sst_list.push(s.clone());
                        sst_map.insert(s.clone(), idx);
                    }
                }
            }
        }
    }

    // Reserve BOUNDSHEET records (patch 4B lbPlyPos offsets after writing sheets)
    let mut boundsheet_pos_offsets: Vec<usize> = Vec::with_capacity(sheets.len());
    for sh in sheets {
        let u16s: Vec<u16> = sh.name.encode_utf16().take(31).collect();
        let mut payload = Vec::with_capacity(8 + u16s.len() * 2);
        payload.extend_from_slice(&0u32.to_le_bytes()); // lbPlyPos placeholder
        payload.push(0); // visible
        payload.push(0); // worksheet
        payload.push(u16s.len() as u8);
        payload.push(0x01); // UTF-16LE flag
        for cu in u16s {
            payload.extend_from_slice(&cu.to_le_bytes());
        }
        let lb_offset = out.len() + 4;
        write_biff_rec(&mut out, 0x0085, &payload);
        boundsheet_pos_offsets.push(lb_offset);
    }

    // SST record (0x00FC) if non-empty
    if !sst_list.is_empty() {
        let mut sst_payload = Vec::new();
        sst_payload.extend_from_slice(&total_str_refs.to_le_bytes());
        sst_payload.extend_from_slice(&(sst_list.len() as u32).to_le_bytes());
        for s in &sst_list {
            let u16s: Vec<u16> = s.encode_utf16().take(4000).collect();
            sst_payload.extend_from_slice(&(u16s.len() as u16).to_le_bytes());
            sst_payload.push(0x01); // UTF-16LE
            for cu in u16s {
                sst_payload.extend_from_slice(&cu.to_le_bytes());
            }
        }
        if sst_payload.len() <= 8224 {
            write_biff_rec(&mut out, 0x00FC, &sst_payload);
        } else {
            write_biff_rec(&mut out, 0x00FC, &sst_payload[..8224]);
            let mut rem = &sst_payload[8224..];
            while !rem.is_empty() {
                let take = rem.len().min(8224);
                write_biff_rec(&mut out, 0x003C, &rem[..take]);
                rem = &rem[take..];
            }
        }
    }

    // Globals EOF
    write_biff_rec(&mut out, 0x000A, &[]);

    // Worksheet substreams
    for (s_idx, sh) in sheets.iter().enumerate() {
        let ply_pos = out.len() as u32;
        let off = boundsheet_pos_offsets[s_idx];
        out[off..off + 4].copy_from_slice(&ply_pos.to_le_bytes());

        let mut bof_ws = [0u8; 16];
        bof_ws[0..2].copy_from_slice(&0x0600u16.to_le_bytes());
        bof_ws[2..4].copy_from_slice(&0x0010u16.to_le_bytes());
        write_biff_rec(&mut out, 0x0809, &bof_ws);

        for (r, cells) in sh.iter_all_rows() {
            if r == 0 || r > 65536 {
                continue;
            }
            let r0 = (r - 1) as u16;
            for (c, cell) in cells {
                if c == 0 || c > 256 {
                    continue;
                }
                let c0 = c - 1;
                match &cell.value {
                    CellValue::Blank => {}
                    CellValue::Number(n) => {
                        let mut p = [0u8; 14];
                        p[0..2].copy_from_slice(&r0.to_le_bytes());
                        p[2..4].copy_from_slice(&c0.to_le_bytes());
                        p[6..14].copy_from_slice(&n.to_le_bytes());
                        write_biff_rec(&mut out, 0x0203, &p);
                    }
                    CellValue::Text(s) => {
                        if let Some(&isst) = sst_map.get(s) {
                            let mut p = [0u8; 10];
                            p[0..2].copy_from_slice(&r0.to_le_bytes());
                            p[2..4].copy_from_slice(&c0.to_le_bytes());
                            p[6..10].copy_from_slice(&isst.to_le_bytes());
                            write_biff_rec(&mut out, 0x00FD, &p);
                        }
                    }
                    CellValue::Bool(b) => {
                        let mut p = [0u8; 8];
                        p[0..2].copy_from_slice(&r0.to_le_bytes());
                        p[2..4].copy_from_slice(&c0.to_le_bytes());
                        p[6] = u8::from(*b);
                        p[7] = 0;
                        write_biff_rec(&mut out, 0x0205, &p);
                    }
                    CellValue::Error(e) => {
                        let mut p = [0u8; 8];
                        p[0..2].copy_from_slice(&r0.to_le_bytes());
                        p[2..4].copy_from_slice(&c0.to_le_bytes());
                        p[6] = match e {
                            CalcError::Null => 0x00,
                            CalcError::DivZero => 0x07,
                            CalcError::Value => 0x0F,
                            CalcError::Ref => 0x17,
                            CalcError::Name => 0x1D,
                            CalcError::Num => 0x24,
                            _ => 0x2A,
                        };
                        p[7] = 1;
                        write_biff_rec(&mut out, 0x0205, &p);
                    }
                }
            }
        }
        write_biff_rec(&mut out, 0x000A, &[]);
    }

    out
}

/// Wraps a single binary stream inside a minimal 512-byte-sector OLE2 CFB container.
pub fn wrap_single_stream_ole2(stream_name: &str, stream_data: &[u8]) -> Vec<u8> {
    // Ensure >= 4096 bytes so standard FAT sectors (512B) are used cleanly without MiniFAT
    let mut padded_stream = stream_data.to_vec();
    if padded_stream.len() < 4096 {
        padded_stream.resize(4096, 0);
    }
    let data_len = padded_stream.len();
    let num_data_secs = data_len.div_ceil(512);
    padded_stream.resize(num_data_secs * 512, 0);

    // Sector layout:
    // Sec 0: Directory (4 entries = 512B)
    // Sec 1..=num_data_secs: Stream data
    // Next K sectors: FAT
    let total_non_fat = 1 + num_data_secs;
    let num_fat_secs = (total_non_fat + 16).div_ceil(128);
    let fat_start_sec = total_non_fat;
    let total_secs = total_non_fat + num_fat_secs;

    let mut fat = vec![FREESECT; num_fat_secs * 128];
    fat[0] = ENDOFCHAIN; // Directory sector 0
    for i in 0..num_data_secs {
        let cur = 1 + i;
        fat[cur] = if i + 1 < num_data_secs {
            (cur + 1) as u32
        } else {
            ENDOFCHAIN
        };
    }
    for f in 0..num_fat_secs {
        fat[fat_start_sec + f] = 0xFFFF_FFFD; // FATSECT
    }

    let mut file = vec![0u8; (1 + total_secs) * 512];
    // Header (512B)
    file[0..8].copy_from_slice(&OLE2_MAGIC);
    file[24..26].copy_from_slice(&0x003Eu16.to_le_bytes()); // Minor version
    file[26..28].copy_from_slice(&0x0003u16.to_le_bytes()); // Major version 3 (512B sectors)
    file[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes()); // Little-endian
    file[30..32].copy_from_slice(&9u16.to_le_bytes()); // sector shift = 9 (512B)
    file[32..34].copy_from_slice(&6u16.to_le_bytes()); // mini shift = 6 (64B)
    file[44..48].copy_from_slice(&(num_fat_secs as u32).to_le_bytes());
    file[48..52].copy_from_slice(&0u32.to_le_bytes()); // first dir sector = 0
    file[56..60].copy_from_slice(&4096u32.to_le_bytes()); // mini cutoff = 4096
    file[60..64].copy_from_slice(&ENDOFCHAIN.to_le_bytes()); // first minifat
    file[68..72].copy_from_slice(&ENDOFCHAIN.to_le_bytes()); // first difat
    for i in 0..109usize {
        let val = if i < num_fat_secs {
            (fat_start_sec + i) as u32
        } else {
            FREESECT
        };
        file[76 + i * 4..76 + (i + 1) * 4].copy_from_slice(&val.to_le_bytes());
    }

    // Sec 0 (offset 512): Directory Entry 0 (Root Entry) + Entry 1 (stream_name)
    let dir_off = 512usize;
    let write_dir_name = |buf: &mut [u8], name: &str| {
        let mut u16s: Vec<u16> = name.encode_utf16().take(31).collect();
        u16s.push(0);
        for (k, &cu) in u16s.iter().enumerate() {
            buf[k * 2..k * 2 + 2].copy_from_slice(&cu.to_le_bytes());
        }
        buf[64..66].copy_from_slice(&((u16s.len() * 2) as u16).to_le_bytes());
    };

    write_dir_name(&mut file[dir_off..dir_off + 128], "Root Entry");
    file[dir_off + 66] = 5; // Root Storage
    file[dir_off + 67] = 1; // Black
    file[dir_off + 68..dir_off + 72].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    file[dir_off + 72..dir_off + 76].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    file[dir_off + 76..dir_off + 80].copy_from_slice(&1u32.to_le_bytes()); // child = 1
    file[dir_off + 116..dir_off + 120].copy_from_slice(&ENDOFCHAIN.to_le_bytes());

    let e1 = dir_off + 128;
    write_dir_name(&mut file[e1..e1 + 128], stream_name);
    file[e1 + 66] = 2; // Stream
    file[e1 + 67] = 1;
    file[e1 + 68..e1 + 72].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    file[e1 + 72..e1 + 76].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    file[e1 + 76..e1 + 80].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    file[e1 + 116..e1 + 120].copy_from_slice(&1u32.to_le_bytes()); // start sector = 1
    file[e1 + 120..e1 + 124].copy_from_slice(&(data_len as u32).to_le_bytes());

    // Stream data sectors
    let data_file_off = 512 * 2;
    file[data_file_off..data_file_off + padded_stream.len()].copy_from_slice(&padded_stream);

    // FAT sectors
    let fat_file_off = (1 + fat_start_sec) * 512;
    for (idx, &entry) in fat.iter().enumerate() {
        let bo = fat_file_off + idx * 4;
        file[bo..bo + 4].copy_from_slice(&entry.to_le_bytes());
    }

    file
}
