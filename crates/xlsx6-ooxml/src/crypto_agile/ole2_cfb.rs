use super::*;

// ---------------------------------------------------------------------------
// Minimal Pure-Rust OLE2 MS-CFB v3 Container Writer & Reader
// ---------------------------------------------------------------------------
// Packages `EncryptionInfo` and `EncryptedPackage` streams into a valid Microsoft Compound
// File Binary (v3, 512-byte sectors) file so encrypted `.xlsx` containers roundtrip cleanly.

pub(super) const CFB_SECTOR_SIZE: usize = 512;
pub(super) const CFB_FREESECT: u32 = 0xFFFF_FFFF;
pub(super) const CFB_ENDOFCHAIN: u32 = 0xFFFF_FFFE;
pub(super) const CFB_FATSECT: u32 = 0xFFFF_FFFD;
pub(super) const CFB_NOSTREAM: u32 = 0xFFFF_FFFF;

/// Wraps `EncryptionInfo` and `EncryptedPackage` streams into a spec-compliant OLE2 CFB v3 binary.
///
/// Uses regular 512-byte sectors (sets `miniStreamCutoffSize = 0` or pads both streams cleanly
/// into regular FAT chains) for maximum simplicity and zero mini-FAT indirection overhead.
pub fn write_agile_ole2_container(
    encryption_info: &[u8],
    encrypted_package: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let info_sectors = encryption_info.len().div_ceil(CFB_SECTOR_SIZE).max(1);
    let pkg_sectors = encrypted_package.len().div_ceil(CFB_SECTOR_SIZE).max(1);

    // Layout (sector indices):
    // 0: Directory sector (4 x 128-byte entries: Root Entry, EncryptionInfo, EncryptedPackage, Unused)
    // 1..1+info_sectors: EncryptionInfo stream
    // 1+info_sectors..1+info_sectors+pkg_sectors: EncryptedPackage stream
    // Remaining: FAT sectors (128 u32 entries per 512-byte FAT sector)
    let dir_sector = 0u32;
    let info_start = 1u32;
    let pkg_start = info_start + info_sectors as u32;
    let data_and_dir_sectors = 1 + info_sectors + pkg_sectors;

    // Solve for number of FAT sectors needed (fixed-point loop, converges in 2 iterations)
    let mut fat_sectors = 1usize;
    loop {
        let total = data_and_dir_sectors + fat_sectors;
        let needed = total.div_ceil(128);
        if needed <= fat_sectors {
            break;
        }
        fat_sectors = needed;
    }
    if fat_sectors > 109 {
        return Err(CryptoError::SecurityLimitExceeded(
            "CFB container exceeds 109 inline DIFAT sectors (~7 MiB single-level limit)",
        ));
    }

    let fat_start = data_and_dir_sectors as u32;
    let total_sectors = data_and_dir_sectors + fat_sectors;

    // Build FAT table
    let mut fat = vec![CFB_FREESECT; fat_sectors * 128];
    fat[dir_sector as usize] = CFB_ENDOFCHAIN;
    for i in 0..info_sectors {
        let cur = info_start as usize + i;
        fat[cur] = if i + 1 == info_sectors {
            CFB_ENDOFCHAIN
        } else {
            (cur + 1) as u32
        };
    }
    for i in 0..pkg_sectors {
        let cur = pkg_start as usize + i;
        fat[cur] = if i + 1 == pkg_sectors {
            CFB_ENDOFCHAIN
        } else {
            (cur + 1) as u32
        };
    }
    for i in 0..fat_sectors {
        fat[fat_start as usize + i] = CFB_FATSECT;
    }

    let mut out = vec![0u8; CFB_SECTOR_SIZE * (1 + total_sectors)];

    // 1. Write 512-byte CFB v3 Header
    let hdr = &mut out[..CFB_SECTOR_SIZE];
    hdr[0..8].copy_from_slice(&OLE2_CFB_MAGIC);
    // Minor version 0x003E, Major version 0x0003 (v3 = 512-byte sectors)
    hdr[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
    hdr[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
    // Byte order 0xFFFE (little-endian)
    hdr[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
    // Sector shift = 9 (512 bytes), Mini sector shift = 6 (64 bytes)
    hdr[30..32].copy_from_slice(&9u16.to_le_bytes());
    hdr[32..34].copy_from_slice(&6u16.to_le_bytes());
    // Number of FAT sectors
    hdr[44..48].copy_from_slice(&(fat_sectors as u32).to_le_bytes());
    // First Directory sector location
    hdr[48..52].copy_from_slice(&dir_sector.to_le_bytes());
    // Mini stream cutoff = 0 (all streams stored in regular sectors!)
    hdr[56..60].copy_from_slice(&0u32.to_le_bytes());
    // First Mini FAT sector = ENDOFCHAIN, count = 0
    hdr[60..64].copy_from_slice(&CFB_ENDOFCHAIN.to_le_bytes());
    hdr[64..68].copy_from_slice(&0u32.to_le_bytes());
    // First DIFAT sector = ENDOFCHAIN, count = 0
    hdr[68..72].copy_from_slice(&CFB_ENDOFCHAIN.to_le_bytes());
    hdr[72..76].copy_from_slice(&0u32.to_le_bytes());
    // Inline DIFAT[0..109]
    for i in 0..109 {
        let val = if i < fat_sectors {
            fat_start + i as u32
        } else {
            CFB_FREESECT
        };
        let off = 76 + i * 4;
        hdr[off..off + 4].copy_from_slice(&val.to_le_bytes());
    }

    // 2. Write Directory Sector (sector 0 -> file offset 512)
    let dir_off = CFB_SECTOR_SIZE;
    write_cfb_dir_entry(
        &mut out[dir_off..dir_off + 128],
        "Root Entry",
        5, // Root Storage
        CFB_NOSTREAM,
        CFB_NOSTREAM,
        1, // Child: EncryptionInfo
        CFB_ENDOFCHAIN,
        0,
    );
    write_cfb_dir_entry(
        &mut out[dir_off + 128..dir_off + 256],
        "EncryptionInfo",
        2, // Stream
        CFB_NOSTREAM,
        2, // Right sibling: EncryptedPackage
        CFB_NOSTREAM,
        info_start,
        encryption_info.len() as u64,
    );
    write_cfb_dir_entry(
        &mut out[dir_off + 256..dir_off + 384],
        "EncryptedPackage",
        2, // Stream
        CFB_NOSTREAM,
        CFB_NOSTREAM,
        CFB_NOSTREAM,
        pkg_start,
        encrypted_package.len() as u64,
    );

    // 3. Write EncryptionInfo & EncryptedPackage payload sectors
    let info_off = CFB_SECTOR_SIZE * (1 + info_start as usize);
    out[info_off..info_off + encryption_info.len()].copy_from_slice(encryption_info);

    let pkg_off = CFB_SECTOR_SIZE * (1 + pkg_start as usize);
    out[pkg_off..pkg_off + encrypted_package.len()].copy_from_slice(encrypted_package);

    // 4. Write FAT sectors
    let fat_off = CFB_SECTOR_SIZE * (1 + fat_start as usize);
    for (idx, &entry) in fat.iter().enumerate() {
        let p = fat_off + idx * 4;
        out[p..p + 4].copy_from_slice(&entry.to_le_bytes());
    }

    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_cfb_dir_entry(
    slot: &mut [u8],
    name: &str,
    obj_type: u8,
    left_sib: u32,
    right_sib: u32,
    child: u32,
    start_sector: u32,
    stream_size: u64,
) {
    let mut name_utf16: Vec<u16> = name.encode_utf16().collect();
    name_utf16.push(0); // NUL terminator
    for (i, &u) in name_utf16.iter().take(32).enumerate() {
        slot[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
    let name_bytes_len = (name_utf16.len().min(32) * 2) as u16;
    slot[64..66].copy_from_slice(&name_bytes_len.to_le_bytes());
    slot[66] = obj_type;
    slot[67] = 1; // Color = Black
    slot[68..72].copy_from_slice(&left_sib.to_le_bytes());
    slot[72..76].copy_from_slice(&right_sib.to_le_bytes());
    slot[76..80].copy_from_slice(&child.to_le_bytes());
    slot[116..120].copy_from_slice(&start_sector.to_le_bytes());
    slot[120..128].copy_from_slice(&stream_size.to_le_bytes());
}

/// Extracts `(EncryptionInfo, EncryptedPackage)` streams from an OLE2 MS-CFB v3 container
/// with Fail-Closed loop/bounds detection.
pub fn read_agile_ole2_container(
    bytes: &[u8],
    limits: AgileCryptoLimits,
) -> Result<(Vec<u8>, Vec<u8>), CryptoError> {
    if bytes.len() < CFB_SECTOR_SIZE || bytes[0..8] != OLE2_CFB_MAGIC {
        return Err(CryptoError::InvalidOle2Container("missing OLE2 CFB magic"));
    }
    let sector_shift = u16::from_le_bytes([bytes[30], bytes[31]]);
    if sector_shift != 9 && sector_shift != 12 {
        return Err(CryptoError::InvalidOle2Container(
            "unsupported sector shift",
        ));
    }
    let sector_size = 1usize << sector_shift;
    let total_sectors = bytes.len().saturating_sub(CFB_SECTOR_SIZE) / sector_size;
    let num_fat_sectors = u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]) as usize;
    let first_dir_sector = u32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]);
    let mini_cutoff = u32::from_le_bytes([bytes[56], bytes[57], bytes[58], bytes[59]]) as usize;

    if num_fat_sectors == 0 || num_fat_sectors > 109 {
        return Err(CryptoError::InvalidOle2Container(
            "unsupported FAT sector count",
        ));
    }

    // Reconstruct FAT from inline DIFAT entries
    let mut fat = Vec::with_capacity(num_fat_sectors * (sector_size / 4));
    for i in 0..num_fat_sectors {
        let off = 76 + i * 4;
        let fat_sect =
            u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        let sec_data = cfb_sector_slice(bytes, sector_size, fat_sect)?;
        for chunk in sec_data.chunks_exact(4) {
            fat.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
    }

    // Read directory chain with cycle bound
    let dir_bytes = read_cfb_chain(
        bytes,
        sector_size,
        &fat,
        first_dir_sector,
        total_sectors.min(4096),
    )?;

    let mut enc_info: Option<Vec<u8>> = None;
    let mut enc_pkg: Option<Vec<u8>> = None;

    for entry in dir_bytes.chunks_exact(128) {
        let obj_type = entry[66];
        if obj_type != 2 {
            continue;
        }
        let name_len = u16::from_le_bytes([entry[64], entry[65]]) as usize;
        if !(2..=64).contains(&name_len) || name_len % 2 != 0 {
            continue;
        }
        let mut units = Vec::with_capacity(name_len / 2);
        for pair in entry[..name_len - 2].chunks_exact(2) {
            units.push(u16::from_le_bytes([pair[0], pair[1]]));
        }
        let name = String::from_utf16_lossy(&units);
        let start_sect = u32::from_le_bytes([entry[116], entry[117], entry[118], entry[119]]);
        let size = if sector_shift == 9 {
            u32::from_le_bytes([entry[120], entry[121], entry[122], entry[123]]) as usize
        } else {
            u64::from_le_bytes([
                entry[120], entry[121], entry[122], entry[123], entry[124], entry[125], entry[126],
                entry[127],
            ]) as usize
        };
        if size > limits.max_plaintext_bytes.saturating_add(4096) {
            return Err(CryptoError::SecurityLimitExceeded(
                "CFB stream size exceeds limit",
            ));
        }
        if size < mini_cutoff && mini_cutoff > 0 {
            return Err(CryptoError::InvalidOle2Container(
                "mini-FAT stream storage requires full mini-stream extraction",
            ));
        }
        if name == "EncryptionInfo" {
            let mut raw = read_cfb_chain(bytes, sector_size, &fat, start_sect, total_sectors)?;
            if raw.len() < size {
                return Err(CryptoError::InvalidOle2Container(
                    "truncated EncryptionInfo",
                ));
            }
            raw.truncate(size);
            enc_info = Some(raw);
        } else if name == "EncryptedPackage" {
            let mut raw = read_cfb_chain(bytes, sector_size, &fat, start_sect, total_sectors)?;
            if raw.len() < size {
                return Err(CryptoError::InvalidOle2Container(
                    "truncated EncryptedPackage",
                ));
            }
            raw.truncate(size);
            enc_pkg = Some(raw);
        }
    }

    match (enc_info, enc_pkg) {
        (Some(i), Some(p)) => Ok((i, p)),
        _ => Err(CryptoError::InvalidOle2Container(
            "missing EncryptionInfo or EncryptedPackage stream",
        )),
    }
}

pub(super) fn cfb_sector_slice(
    bytes: &[u8],
    sector_size: usize,
    sect: u32,
) -> Result<&[u8], CryptoError> {
    let start = CFB_SECTOR_SIZE
        .checked_add(
            (sect as usize)
                .checked_mul(sector_size)
                .ok_or(CryptoError::InvalidOle2Container("sector offset overflow"))?,
        )
        .ok_or(CryptoError::InvalidOle2Container("sector offset overflow"))?;
    let end = start
        .checked_add(sector_size)
        .ok_or(CryptoError::InvalidOle2Container("sector end overflow"))?;
    if end > bytes.len() {
        return Err(CryptoError::InvalidOle2Container("sector out of bounds"));
    }
    Ok(&bytes[start..end])
}

pub(super) fn read_cfb_chain(
    bytes: &[u8],
    sector_size: usize,
    fat: &[u32],
    start_sector: u32,
    max_steps: usize,
) -> Result<Vec<u8>, CryptoError> {
    let mut out = Vec::new();
    let mut cur = start_sector;
    let mut steps = 0usize;
    while cur != CFB_ENDOFCHAIN && cur != CFB_FREESECT {
        if steps >= max_steps {
            return Err(CryptoError::InvalidOle2Container("FAT sector chain cycle"));
        }
        out.extend_from_slice(cfb_sector_slice(bytes, sector_size, cur)?);
        let next = *fat
            .get(cur as usize)
            .ok_or(CryptoError::InvalidOle2Container("FAT index out of range"))?;
        cur = next;
        steps += 1;
    }
    Ok(out)
}
