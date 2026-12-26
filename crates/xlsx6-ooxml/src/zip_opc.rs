use crate::deflate::{deflate_compress, deflate_decompress_bounded, DeflateError};
use std::collections::{BTreeMap, HashSet};

pub const OLE2_CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OoxmlError {
    EncryptedOle2Container,
    LegacyBiffXlsContainer,
    InvalidZipContainer(&'static str),
    ZipLimitExceeded(&'static str),
    UnsafeZipPath(&'static str),
    DuplicateZipEntry(String),
    UnsupportedCompression(u16),
    Deflate(DeflateError),
    CrcMismatch,
    MalformedXml(&'static str),
    ForbiddenXmlDtdOrEntity,
    SecurityLimitExceeded(&'static str),
    InvalidSharedStringIndex(usize),
}

impl std::fmt::Display for OoxmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OoxmlError::EncryptedOle2Container => {
                write!(f, "encrypted OLE2 container requires password decryption")
            }
            OoxmlError::LegacyBiffXlsContainer => {
                write!(f, "legacy binary BIFF8 .xls container is not OOXML ZIP")
            }
            OoxmlError::InvalidZipContainer(msg) => write!(f, "invalid ZIP container: {}", msg),
            OoxmlError::ZipLimitExceeded(msg) => write!(f, "ZIP security limit exceeded: {}", msg),
            OoxmlError::UnsafeZipPath(msg) => write!(f, "unsafe ZIP entry path: {}", msg),
            OoxmlError::DuplicateZipEntry(name) => write!(f, "duplicate ZIP entry '{}'", name),
            OoxmlError::UnsupportedCompression(method) => {
                write!(f, "unsupported ZIP compression method {}", method)
            }
            OoxmlError::Deflate(e) => write!(f, "DEFLATE decompression error: {}", e),
            OoxmlError::CrcMismatch => write!(f, "ZIP entry CRC-32 checksum mismatch"),
            OoxmlError::MalformedXml(msg) => write!(f, "malformed OOXML XML: {}", msg),
            OoxmlError::ForbiddenXmlDtdOrEntity => {
                write!(f, "forbidden XML DOCTYPE or ENTITY declaration")
            }
            OoxmlError::SecurityLimitExceeded(msg) => {
                write!(f, "OOXML security limit exceeded: {}", msg)
            }
            OoxmlError::InvalidSharedStringIndex(idx) => {
                write!(f, "shared string index {} out of bounds", idx)
            }
        }
    }
}

impl std::error::Error for OoxmlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OoxmlError::Deflate(e) => Some(e),
            _ => None,
        }
    }
}

/// Fail-Closed ZIP/OPC archive security limits enforced by [`read_opc_zip_with_limits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ZipSecurityLimits {
    pub max_entries: usize,
    pub max_single_entry_bytes: usize,
    pub max_total_uncompressed_bytes: usize,
    pub max_compression_ratio: usize,
    pub ratio_check_floor_bytes: usize,
}

impl ZipSecurityLimits {
    /// Returns the default Fail-Closed ZIP security limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns stricter Fail-Closed ZIP security limits (`max_entries = 4_096`, `max_compression_ratio = 100`).
    pub fn strict() -> Self {
        Self {
            max_entries: 4_096,
            max_single_entry_bytes: 128 * 1024 * 1024,
            max_total_uncompressed_bytes: 512 * 1024 * 1024,
            max_compression_ratio: 100,
            ratio_check_floor_bytes: 65_536,
        }
    }

    /// Sets the maximum allowed ZIP archive entry count.
    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = max_entries;
        self
    }

    /// Sets the maximum uncompressed byte size allowed for a single entry.
    pub fn with_max_single_entry_bytes(mut self, max_single_entry_bytes: usize) -> Self {
        self.max_single_entry_bytes = max_single_entry_bytes;
        self
    }

    /// Sets the maximum cumulative uncompressed byte size across the archive.
    pub fn with_max_total_uncompressed_bytes(
        mut self,
        max_total_uncompressed_bytes: usize,
    ) -> Self {
        self.max_total_uncompressed_bytes = max_total_uncompressed_bytes;
        self
    }

    /// Sets the maximum allowed uncompressed-to-compressed ratio above `ratio_check_floor_bytes`.
    pub fn with_max_compression_ratio(mut self, max_compression_ratio: usize) -> Self {
        self.max_compression_ratio = max_compression_ratio;
        self
    }

    /// Sets the uncompressed byte threshold above which `max_compression_ratio` is enforced.
    pub fn with_ratio_check_floor_bytes(mut self, ratio_check_floor_bytes: usize) -> Self {
        self.ratio_check_floor_bytes = ratio_check_floor_bytes;
        self
    }
}

impl Default for ZipSecurityLimits {
    fn default() -> Self {
        Self {
            max_entries: 16_384,
            max_single_entry_bytes: 128 * 1024 * 1024,
            max_total_uncompressed_bytes: 512 * 1024 * 1024,
            max_compression_ratio: 200,
            ratio_check_floor_bytes: 65_536,
        }
    }
}

const fn build_crc32_lut() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32_LUT: [u32; 256] = build_crc32_lut();

/// Table-accelerated IEEE 802.3 CRC-32 using a compile-time `const [u32; 256]` Sarwate lookup table.
#[inline]
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_LUT[idx];
    }
    !crc
}

pub fn validate_and_normalize_opc_path(raw_name: &str) -> Result<Option<String>, OoxmlError> {
    if raw_name.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(OoxmlError::UnsafeZipPath(
            "control character in ZIP entry path",
        ));
    }
    let replaced = raw_name.replace('\\', "/");
    if replaced.len() >= 2 && replaced.as_bytes()[1] == b':' {
        return Err(OoxmlError::UnsafeZipPath(
            "drive-letter prefix in ZIP entry path",
        ));
    }
    if replaced.starts_with("//") {
        return Err(OoxmlError::UnsafeZipPath("UNC prefix in ZIP entry path"));
    }
    let trimmed = replaced.trim_start_matches('/');
    if trimmed.is_empty() || trimmed.ends_with('/') {
        for seg in trimmed.split('/') {
            if seg == ".." {
                return Err(OoxmlError::UnsafeZipPath(
                    "path traversal '..' segment forbidden",
                ));
            }
        }
        return Ok(None);
    }
    let mut clean_segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            return Err(OoxmlError::UnsafeZipPath(
                "empty or '.' segment in ZIP entry path",
            ));
        }
        if seg == ".." {
            return Err(OoxmlError::UnsafeZipPath(
                "path traversal '..' segment forbidden",
            ));
        }
        clean_segments.push(seg);
    }
    Ok(Some(clean_segments.join("/")))
}

/// Pure-Rust ZIP / ZIP64 OPC writer compressing entries via Method 8 (`DEFLATE`) with automatic
/// Method 0 (`STORED`) fallback and seamless ZIP64 EOCD promotion above `65,534` entries or `4 GiB`.
pub fn write_opc_zip(entries: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();
    let mut entry_count_u64 = 0u64;

    for (name, raw_data) in entries {
        let offset_u64 = out.len() as u64;
        let crc = crc32_ieee(raw_data);
        let uncomp_u64 = raw_data.len() as u64;

        let deflated = if raw_data.len() >= 48 {
            Some(deflate_compress(raw_data))
        } else {
            None
        };

        let (method, payload): (u16, &[u8]) = match &deflated {
            Some(comp) if comp.len() < raw_data.len() => (8, comp.as_slice()),
            _ => (0, raw_data.as_slice()),
        };
        let comp_u64 = payload.len() as u64;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).unwrap_or(u16::MAX);
        let name_slice = &name_bytes[..name_len as usize];

        let need_entry_zip64 =
            uncomp_u64 >= 0xFFFF_FFFF || comp_u64 >= 0xFFFF_FFFF || offset_u64 >= 0xFFFF_FFFF;
        let version_needed: u16 = if need_entry_zip64 { 45 } else { 20 };

        let mut local_extra = Vec::new();
        let (local_comp32, local_uncomp32) = if uncomp_u64 >= 0xFFFF_FFFF || comp_u64 >= 0xFFFF_FFFF
        {
            local_extra.extend_from_slice(&0x0001u16.to_le_bytes());
            local_extra.extend_from_slice(&16u16.to_le_bytes());
            local_extra.extend_from_slice(&uncomp_u64.to_le_bytes());
            local_extra.extend_from_slice(&comp_u64.to_le_bytes());
            (0xFFFF_FFFFu32, 0xFFFF_FFFFu32)
        } else {
            (comp_u64 as u32, uncomp_u64 as u32)
        };

        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&version_needed.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x5996u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&local_comp32.to_le_bytes());
        out.extend_from_slice(&local_uncomp32.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&(local_extra.len() as u16).to_le_bytes());
        out.extend_from_slice(name_slice);
        out.extend_from_slice(&local_extra);
        out.extend_from_slice(payload);

        let mut cd_extra = Vec::new();
        let mut cd_extra_payload = Vec::new();
        let cd_uncomp32 = if uncomp_u64 >= 0xFFFF_FFFF {
            cd_extra_payload.extend_from_slice(&uncomp_u64.to_le_bytes());
            0xFFFF_FFFFu32
        } else {
            uncomp_u64 as u32
        };
        let cd_comp32 = if comp_u64 >= 0xFFFF_FFFF {
            cd_extra_payload.extend_from_slice(&comp_u64.to_le_bytes());
            0xFFFF_FFFFu32
        } else {
            comp_u64 as u32
        };
        let cd_offset32 = if offset_u64 >= 0xFFFF_FFFF {
            cd_extra_payload.extend_from_slice(&offset_u64.to_le_bytes());
            0xFFFF_FFFFu32
        } else {
            offset_u64 as u32
        };
        if !cd_extra_payload.is_empty() {
            cd_extra.extend_from_slice(&0x0001u16.to_le_bytes());
            cd_extra.extend_from_slice(&(cd_extra_payload.len() as u16).to_le_bytes());
            cd_extra.extend_from_slice(&cd_extra_payload);
        }

        central_dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central_dir.extend_from_slice(&version_needed.to_le_bytes());
        central_dir.extend_from_slice(&version_needed.to_le_bytes());
        central_dir.extend_from_slice(&0x0800u16.to_le_bytes());
        central_dir.extend_from_slice(&method.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0x5996u16.to_le_bytes());
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&cd_comp32.to_le_bytes());
        central_dir.extend_from_slice(&cd_uncomp32.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&(cd_extra.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes());
        central_dir.extend_from_slice(&cd_offset32.to_le_bytes());
        central_dir.extend_from_slice(name_slice);
        central_dir.extend_from_slice(&cd_extra);

        entry_count_u64 += 1;
    }

    let cd_offset_u64 = out.len() as u64;
    let cd_size_u64 = central_dir.len() as u64;
    out.extend_from_slice(&central_dir);

    let need_zip64_eocd =
        entry_count_u64 >= 0xFFFF || cd_offset_u64 >= 0xFFFF_FFFF || cd_size_u64 >= 0xFFFF_FFFF;

    if need_zip64_eocd {
        let zip64_eocd_offset = out.len() as u64;
        // ZIP64 End of Central Directory Record (0x06064B50)
        out.extend_from_slice(&0x0606_4B50u32.to_le_bytes());
        out.extend_from_slice(&44u64.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&entry_count_u64.to_le_bytes());
        out.extend_from_slice(&entry_count_u64.to_le_bytes());
        out.extend_from_slice(&cd_size_u64.to_le_bytes());
        out.extend_from_slice(&cd_offset_u64.to_le_bytes());

        // ZIP64 End of Central Directory Locator (0x07064B50)
        out.extend_from_slice(&0x0706_4B50u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&zip64_eocd_offset.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
    }

    let eocd_entries16 = if entry_count_u64 >= 0xFFFF {
        0xFFFFu16
    } else {
        entry_count_u64 as u16
    };
    let eocd_cd_size32 = if cd_size_u64 >= 0xFFFF_FFFF {
        0xFFFF_FFFFu32
    } else {
        cd_size_u64 as u32
    };
    let eocd_cd_offset32 = if cd_offset_u64 >= 0xFFFF_FFFF {
        0xFFFF_FFFFu32
    } else {
        cd_offset_u64 as u32
    };

    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&eocd_entries16.to_le_bytes());
    out.extend_from_slice(&eocd_entries16.to_le_bytes());
    out.extend_from_slice(&eocd_cd_size32.to_le_bytes());
    out.extend_from_slice(&eocd_cd_offset32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    out
}

fn read_u64_le(slice: &[u8], off: usize) -> Option<u64> {
    let end = off.checked_add(8)?;
    let b = slice.get(off..end)?;
    Some(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

fn parse_zip64_extra_fields(
    extra: &[u8],
    need_uncomp: bool,
    need_comp: bool,
    need_offset: bool,
) -> Option<(Option<usize>, Option<usize>, Option<usize>)> {
    let mut i = 0usize;
    while i.checked_add(4)? <= extra.len() {
        let header_id = u16::from_le_bytes([extra[i], extra[i + 1]]);
        let data_size = u16::from_le_bytes([extra[i + 2], extra[i + 3]]) as usize;
        let field_end = i.checked_add(4)?.checked_add(data_size)?;
        if field_end > extra.len() {
            return None;
        }
        if header_id == 0x0001 {
            let payload = &extra[i + 4..field_end];
            let mut cursor = 0usize;
            let uncomp = if need_uncomp {
                let v = read_u64_le(payload, cursor)?;
                cursor += 8;
                Some(usize::try_from(v).ok()?)
            } else {
                None
            };
            let comp = if need_comp {
                let v = read_u64_le(payload, cursor)?;
                cursor += 8;
                Some(usize::try_from(v).ok()?)
            } else {
                None
            };
            let offset = if need_offset {
                let v = read_u64_le(payload, cursor)?;
                Some(usize::try_from(v).ok()?)
            } else {
                None
            };
            return Some((uncomp, comp, offset));
        }
        i = field_end;
    }
    None
}

/// Pure-Rust ZIP / ZIP64 OPC reader with default Fail-Closed security bounds.
pub fn read_opc_zip(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, OoxmlError> {
    read_opc_zip_with_limits(bytes, &ZipSecurityLimits::default())
}

/// Pure-Rust ZIP / ZIP64 OPC reader enforcing checked slice bounds, single/cumulative decompression
/// ceilings, compression-ratio bomb defense, path-traversal (`..`) blocking, and duplicate-entry rejection.
pub fn read_opc_zip_with_limits(
    bytes: &[u8],
    limits: &ZipSecurityLimits,
) -> Result<BTreeMap<String, Vec<u8>>, OoxmlError> {
    if bytes.len() >= 8 && bytes[..8] == OLE2_CFB_MAGIC {
        return Err(OoxmlError::EncryptedOle2Container);
    }
    if bytes.len() < 22 {
        return Err(OoxmlError::InvalidZipContainer("archive shorter than EOCD"));
    }
    let mut eocd_pos = None;
    let min_search = bytes.len().saturating_sub(65_557);
    for idx in (min_search..=bytes.len() - 22).rev() {
        if bytes[idx..idx + 4] == 0x0605_4B50u32.to_le_bytes() {
            let comment_len = u16::from_le_bytes([bytes[idx + 20], bytes[idx + 21]]) as usize;
            if idx + 22 + comment_len == bytes.len() {
                eocd_pos = Some(idx);
                break;
            }
            if eocd_pos.is_none() {
                eocd_pos = Some(idx);
            }
        }
    }
    let eocd = eocd_pos.ok_or(OoxmlError::InvalidZipContainer("missing EOCD signature"))?;
    let raw_entries16 = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]);
    let raw_cd_offset32 = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]);

    let (total_entries, cd_offset) = if eocd >= 20
        && bytes[eocd - 20..eocd - 16] == 0x0706_4B50u32.to_le_bytes()
    {
        let loc_off = eocd - 20;
        let z64_off_u64 = read_u64_le(bytes, loc_off + 8)
            .ok_or(OoxmlError::InvalidZipContainer("corrupt ZIP64 locator"))?;
        let z64_off = usize::try_from(z64_off_u64)
            .map_err(|_| OoxmlError::InvalidZipContainer("ZIP64 EOCD offset overflow"))?;
        let z64_end = z64_off
            .checked_add(56)
            .ok_or(OoxmlError::InvalidZipContainer(
                "ZIP64 EOCD bounds overflow",
            ))?;
        if z64_end > bytes.len() || bytes[z64_off..z64_off + 4] != 0x0606_4B50u32.to_le_bytes() {
            return Err(OoxmlError::InvalidZipContainer("corrupt ZIP64 EOCD record"));
        }
        let entries_u64 = read_u64_le(bytes, z64_off + 32)
            .ok_or(OoxmlError::InvalidZipContainer("corrupt ZIP64 entry count"))?;
        let cd_off_u64 = read_u64_le(bytes, z64_off + 48)
            .ok_or(OoxmlError::InvalidZipContainer("corrupt ZIP64 cd offset"))?;
        (
            usize::try_from(entries_u64)
                .map_err(|_| OoxmlError::ZipLimitExceeded("entry count exceeds usize"))?,
            usize::try_from(cd_off_u64)
                .map_err(|_| OoxmlError::InvalidZipContainer("cd offset exceeds usize"))?,
        )
    } else {
        if raw_entries16 == 0xFFFF || raw_cd_offset32 == 0xFFFF_FFFF {
            return Err(OoxmlError::InvalidZipContainer(
                "missing ZIP64 locator for sentinel EOCD",
            ));
        }
        (raw_entries16 as usize, raw_cd_offset32 as usize)
    };

    if total_entries > limits.max_entries {
        return Err(OoxmlError::ZipLimitExceeded(
            "ZIP archive entry count exceeds maximum allowed",
        ));
    }
    if cd_offset > bytes.len() {
        return Err(OoxmlError::InvalidZipContainer(
            "central directory offset out of bounds",
        ));
    }

    let mut pos = cd_offset;
    let mut seen_lower: HashSet<String> = HashSet::with_capacity(total_entries.min(4_096));
    let mut occupied_ranges: Vec<(usize, usize)> = Vec::with_capacity(total_entries.min(4_096));

    struct ValidatedZipEntry {
        name: String,
        method: u16,
        expected_crc: u32,
        data_start: usize,
        data_end: usize,
    }
    let mut validated: Vec<ValidatedZipEntry> = Vec::with_capacity(total_entries.min(4_096));

    for _ in 0..total_entries {
        let fixed_end = pos.checked_add(46).ok_or(OoxmlError::InvalidZipContainer(
            "central directory overflow",
        ))?;
        if fixed_end > bytes.len() || bytes[pos..pos + 4] != 0x0201_4B50u32.to_le_bytes() {
            return Err(OoxmlError::InvalidZipContainer("corrupt central directory"));
        }
        let flags = u16::from_le_bytes([bytes[pos + 8], bytes[pos + 9]]);
        if (flags & 0x0001) != 0 {
            return Err(OoxmlError::InvalidZipContainer(
                "encrypted ZIP entry unsupported",
            ));
        }
        let method = u16::from_le_bytes([bytes[pos + 10], bytes[pos + 11]]);
        let expected_crc = u32::from_le_bytes([
            bytes[pos + 16],
            bytes[pos + 17],
            bytes[pos + 18],
            bytes[pos + 19],
        ]);
        let raw_comp32 = u32::from_le_bytes([
            bytes[pos + 20],
            bytes[pos + 21],
            bytes[pos + 22],
            bytes[pos + 23],
        ]);
        let raw_uncomp32 = u32::from_le_bytes([
            bytes[pos + 24],
            bytes[pos + 25],
            bytes[pos + 26],
            bytes[pos + 27],
        ]);
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        let raw_local_off32 = u32::from_le_bytes([
            bytes[pos + 42],
            bytes[pos + 43],
            bytes[pos + 44],
            bytes[pos + 45],
        ]);

        let name_end = fixed_end
            .checked_add(name_len)
            .ok_or(OoxmlError::InvalidZipContainer(
                "CD filename length overflow",
            ))?;
        let extra_end = name_end
            .checked_add(extra_len)
            .ok_or(OoxmlError::InvalidZipContainer("CD extra length overflow"))?;
        let next_pos =
            extra_end
                .checked_add(comment_len)
                .ok_or(OoxmlError::InvalidZipContainer(
                    "CD comment length overflow",
                ))?;
        if next_pos > bytes.len() {
            return Err(OoxmlError::InvalidZipContainer(
                "truncated central directory entry",
            ));
        }

        let cd_name_bytes = &bytes[fixed_end..name_end];
        let raw_name = std::str::from_utf8(cd_name_bytes)
            .map_err(|_| OoxmlError::InvalidZipContainer("non-UTF8 entry path"))?;
        let extra_slice = &bytes[name_end..extra_end];
        pos = next_pos;

        let need_u = raw_uncomp32 == 0xFFFF_FFFF;
        let need_c = raw_comp32 == 0xFFFF_FFFF;
        let need_o = raw_local_off32 == 0xFFFF_FFFF;
        let (mut uncomp_hint, mut comp_size, mut local_offset) = (
            raw_uncomp32 as usize,
            raw_comp32 as usize,
            raw_local_off32 as usize,
        );
        if need_u || need_c || need_o {
            let (zu, zc, zo) = parse_zip64_extra_fields(extra_slice, need_u, need_c, need_o)
                .ok_or(OoxmlError::InvalidZipContainer(
                    "missing or corrupt ZIP64 extra field",
                ))?;
            if let Some(u) = zu {
                uncomp_hint = u;
            }
            if let Some(c) = zc {
                comp_size = c;
            }
            if let Some(o) = zo {
                local_offset = o;
            }
        }

        let local_hdr_end = local_offset
            .checked_add(30)
            .ok_or(OoxmlError::InvalidZipContainer(
                "local header offset overflow",
            ))?;
        if local_hdr_end > bytes.len()
            || bytes[local_offset..local_offset + 4] != 0x0403_4B50u32.to_le_bytes()
        {
            return Err(OoxmlError::InvalidZipContainer("corrupt local header"));
        }
        let l_flags = u16::from_le_bytes([bytes[local_offset + 6], bytes[local_offset + 7]]);
        if (l_flags & 0x0001) != 0 {
            return Err(OoxmlError::InvalidZipContainer(
                "encrypted ZIP entry unsupported",
            ));
        }
        let l_method = u16::from_le_bytes([bytes[local_offset + 8], bytes[local_offset + 9]]);
        if l_method != method {
            return Err(OoxmlError::InvalidZipContainer(
                "local header compression method mismatches central directory",
            ));
        }
        let l_crc = u32::from_le_bytes([
            bytes[local_offset + 14],
            bytes[local_offset + 15],
            bytes[local_offset + 16],
            bytes[local_offset + 17],
        ]);
        let l_comp32 = u32::from_le_bytes([
            bytes[local_offset + 18],
            bytes[local_offset + 19],
            bytes[local_offset + 20],
            bytes[local_offset + 21],
        ]);
        let l_uncomp32 = u32::from_le_bytes([
            bytes[local_offset + 22],
            bytes[local_offset + 23],
            bytes[local_offset + 24],
            bytes[local_offset + 25],
        ]);
        let l_name_len =
            u16::from_le_bytes([bytes[local_offset + 26], bytes[local_offset + 27]]) as usize;
        let l_extra_len =
            u16::from_le_bytes([bytes[local_offset + 28], bytes[local_offset + 29]]) as usize;
        let l_name_end =
            local_hdr_end
                .checked_add(l_name_len)
                .ok_or(OoxmlError::InvalidZipContainer(
                    "local header filename length overflow",
                ))?;
        let data_start =
            l_name_end
                .checked_add(l_extra_len)
                .ok_or(OoxmlError::InvalidZipContainer(
                    "local header variable fields overflow",
                ))?;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or(OoxmlError::InvalidZipContainer(
                "entry payload end overflow",
            ))?;
        if data_end > bytes.len() {
            return Err(OoxmlError::InvalidZipContainer("truncated entry payload"));
        }
        if data_end > cd_offset {
            return Err(OoxmlError::InvalidZipContainer(
                "local entry payload overlaps central directory",
            ));
        }

        if &bytes[local_hdr_end..l_name_end] != cd_name_bytes {
            return Err(OoxmlError::InvalidZipContainer(
                "local header filename mismatches central directory",
            ));
        }

        let has_data_descriptor = (l_flags & 0x0008) != 0 || (flags & 0x0008) != 0;
        if !has_data_descriptor {
            if l_crc != expected_crc {
                return Err(OoxmlError::InvalidZipContainer(
                    "local header CRC mismatches central directory",
                ));
            }
            let l_need_u = l_uncomp32 == 0xFFFF_FFFF;
            let l_need_c = l_comp32 == 0xFFFF_FFFF;
            let (mut l_uncomp, mut l_comp) = (l_uncomp32 as usize, l_comp32 as usize);
            if l_need_u || l_need_c {
                let l_extra_slice = &bytes[l_name_end..data_start];
                let (zu, zc, _) =
                    parse_zip64_extra_fields(l_extra_slice, l_need_u, l_need_c, false).ok_or(
                        OoxmlError::InvalidZipContainer(
                            "missing or corrupt local ZIP64 extra field",
                        ),
                    )?;
                if let Some(u) = zu {
                    l_uncomp = u;
                }
                if let Some(c) = zc {
                    l_comp = c;
                }
            }
            if l_comp != comp_size || l_uncomp != uncomp_hint {
                return Err(OoxmlError::InvalidZipContainer(
                    "local header sizes mismatch central directory",
                ));
            }
        } else {
            if l_crc != 0 && l_crc != expected_crc {
                return Err(OoxmlError::InvalidZipContainer(
                    "local header CRC mismatches central directory",
                ));
            }
            if l_comp32 != 0 && l_comp32 != 0xFFFF_FFFF && (l_comp32 as usize) != comp_size {
                return Err(OoxmlError::InvalidZipContainer(
                    "local header compressed size mismatches central directory",
                ));
            }
            if l_uncomp32 != 0 && l_uncomp32 != 0xFFFF_FFFF && (l_uncomp32 as usize) != uncomp_hint
            {
                return Err(OoxmlError::InvalidZipContainer(
                    "local header uncompressed size mismatches central directory",
                ));
            }
        }

        occupied_ranges.push((local_offset, data_end));

        let name = match validate_and_normalize_opc_path(raw_name)? {
            Some(n) => n,
            None => continue,
        };
        if !seen_lower.insert(name.to_ascii_lowercase()) {
            return Err(OoxmlError::DuplicateZipEntry(name));
        }
        if uncomp_hint > limits.max_single_entry_bytes {
            return Err(OoxmlError::ZipLimitExceeded(
                "declared uncompressed entry size exceeds single-entry limit",
            ));
        }

        validated.push(ValidatedZipEntry {
            name,
            method,
            expected_crc,
            data_start,
            data_end,
        });
    }

    occupied_ranges.sort_unstable_by_key(|&(start, _)| start);
    for pair in occupied_ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(OoxmlError::InvalidZipContainer(
                "overlapping local file header data ranges",
            ));
        }
    }

    let mut entries = BTreeMap::new();
    let mut cumulative_uncompressed = 0usize;

    for item in validated {
        let remaining_total = limits
            .max_total_uncompressed_bytes
            .saturating_sub(cumulative_uncompressed);
        let entry_cap = limits.max_single_entry_bytes.min(remaining_total);

        let raw_slice = &bytes[item.data_start..item.data_end];
        let payload = match item.method {
            0 => {
                if raw_slice.len() > entry_cap {
                    return Err(OoxmlError::ZipLimitExceeded(
                        "stored entry exceeds uncompressed byte budget",
                    ));
                }
                raw_slice.to_vec()
            }
            8 => match deflate_decompress_bounded(raw_slice, entry_cap) {
                Ok(buf) => buf,
                Err(DeflateError::OutputLimitExceeded) => {
                    return Err(OoxmlError::ZipLimitExceeded(
                        "DEFLATE entry exceeds uncompressed byte budget",
                    ))
                }
                Err(e) => return Err(OoxmlError::Deflate(e)),
            },
            other => return Err(OoxmlError::UnsupportedCompression(other)),
        };

        if payload.len() > limits.ratio_check_floor_bytes {
            let max_allowed = raw_slice
                .len()
                .max(1)
                .saturating_mul(limits.max_compression_ratio);
            if payload.len() > max_allowed {
                return Err(OoxmlError::ZipLimitExceeded(
                    "ZIP bomb compression ratio exceeded",
                ));
            }
        }
        if crc32_ieee(&payload) != item.expected_crc {
            return Err(OoxmlError::CrcMismatch);
        }
        cumulative_uncompressed = cumulative_uncompressed.checked_add(payload.len()).ok_or(
            OoxmlError::ZipLimitExceeded("cumulative uncompressed size overflow"),
        )?;
        if cumulative_uncompressed > limits.max_total_uncompressed_bytes {
            return Err(OoxmlError::ZipLimitExceeded(
                "cumulative uncompressed size exceeds archive limit",
            ));
        }
        entries.insert(item.name, payload);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_single_zip(name: &str, data: &[u8]) -> Vec<u8> {
        let mut map = BTreeMap::new();
        map.insert(name.to_owned(), data.to_vec());
        write_opc_zip(&map)
    }

    #[test]
    fn rejects_ascii_case_insensitive_duplicate_part_names() {
        let mut map = BTreeMap::new();
        map.insert("xl/Workbook.xml".to_owned(), b"<workbook/>".to_vec());
        map.insert("xl/workbook.xml".to_owned(), b"<workbook/>".to_vec());
        let zip = write_opc_zip(&map);
        let err = read_opc_zip(&zip).unwrap_err();
        assert!(
            matches!(err, OoxmlError::DuplicateZipEntry(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn rejects_lfh_cd_filename_and_metadata_mismatches() {
        // 1. Filename mismatch between LFH and CD
        let mut zip = build_single_zip("xl/a.xml", b"hello");
        // LFH filename starts at offset 30
        zip[33] = b'b';
        let err = read_opc_zip(&zip).unwrap_err();
        assert_eq!(
            err,
            OoxmlError::InvalidZipContainer("local header filename mismatches central directory")
        );

        // 2. Method mismatch between LFH and CD
        let mut zip = build_single_zip("xl/a.xml", b"hello");
        zip[8] = 8; // LFH method=DEFLATE while CD method=STORED
        let err = read_opc_zip(&zip).unwrap_err();
        assert_eq!(
            err,
            OoxmlError::InvalidZipContainer(
                "local header compression method mismatches central directory"
            )
        );

        // 3. CRC mismatch between LFH and CD (without data descriptor flag)
        let mut zip = build_single_zip("xl/a.xml", b"hello");
        zip[14] ^= 0xFF;
        let err = read_opc_zip(&zip).unwrap_err();
        assert_eq!(
            err,
            OoxmlError::InvalidZipContainer("local header CRC mismatches central directory")
        );

        // 4. Size mismatch between LFH and CD (without data descriptor flag)
        let mut zip = build_single_zip("xl/a.xml", b"hello");
        zip[18] = 99;
        let err = read_opc_zip(&zip).unwrap_err();
        assert_eq!(
            err,
            OoxmlError::InvalidZipContainer("local header sizes mismatch central directory")
        );

        // 5. Data descriptor flag (0x0008) with zeroed LFH crc/sizes is accepted
        let mut zip = build_single_zip("xl/a.xml", b"hello");
        let flags = u16::from_le_bytes([zip[6], zip[7]]) | 0x0008;
        zip[6..8].copy_from_slice(&flags.to_le_bytes());
        zip[14..26].fill(0);
        let parsed = read_opc_zip(&zip).expect("streaming data-descriptor zip must pass");
        assert_eq!(
            parsed.get("xl/a.xml").map(Vec::as_slice),
            Some(&b"hello"[..])
        );
    }

    #[test]
    fn rejects_overlapping_local_file_header_data_ranges() {
        // Build custom overlapping archive:
        // Entry 1: LFH at 0, name "a", payload = [LFH of entry 2 + payload of entry 2]
        let name2 = b"b";
        let payload2 = b"xyz";
        let crc2 = crc32_ieee(payload2);
        let mut lfh2 = Vec::new();
        lfh2.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        lfh2.extend_from_slice(&20u16.to_le_bytes());
        lfh2.extend_from_slice(&0x0800u16.to_le_bytes());
        lfh2.extend_from_slice(&0u16.to_le_bytes());
        lfh2.extend_from_slice(&0u16.to_le_bytes());
        lfh2.extend_from_slice(&0u16.to_le_bytes());
        lfh2.extend_from_slice(&crc2.to_le_bytes());
        lfh2.extend_from_slice(&(payload2.len() as u32).to_le_bytes());
        lfh2.extend_from_slice(&(payload2.len() as u32).to_le_bytes());
        lfh2.extend_from_slice(&(name2.len() as u16).to_le_bytes());
        lfh2.extend_from_slice(&0u16.to_le_bytes());
        lfh2.extend_from_slice(name2);
        lfh2.extend_from_slice(payload2);

        let name1 = b"a";
        let payload1 = lfh2.as_slice();
        let crc1 = crc32_ieee(payload1);
        let mut crafted = Vec::new();
        // LFH 1 at offset 0
        crafted.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        crafted.extend_from_slice(&20u16.to_le_bytes());
        crafted.extend_from_slice(&0x0800u16.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(&crc1.to_le_bytes());
        crafted.extend_from_slice(&(payload1.len() as u32).to_le_bytes());
        crafted.extend_from_slice(&(payload1.len() as u32).to_le_bytes());
        crafted.extend_from_slice(&(name1.len() as u16).to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(name1);
        let lfh2_offset = crafted.len() as u32; // Inside entry 1's payload!
        crafted.extend_from_slice(payload1);

        let cd_offset = crafted.len() as u32;
        let mut cd = Vec::new();
        for (nm, crc, len, off) in [
            (name1.as_slice(), crc1, payload1.len() as u32, 0u32),
            (name2.as_slice(), crc2, payload2.len() as u32, lfh2_offset),
        ] {
            cd.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0x0800u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&(nm.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&off.to_le_bytes());
            cd.extend_from_slice(nm);
        }
        let cd_size = cd.len() as u32;
        crafted.extend_from_slice(&cd);
        // EOCD
        crafted.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(&2u16.to_le_bytes());
        crafted.extend_from_slice(&2u16.to_le_bytes());
        crafted.extend_from_slice(&cd_size.to_le_bytes());
        crafted.extend_from_slice(&cd_offset.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());

        let err = read_opc_zip(&crafted).unwrap_err();
        assert_eq!(
            err,
            OoxmlError::InvalidZipContainer("overlapping local file header data ranges")
        );
    }

    #[test]
    fn strict_zip_limits_enforces_tighter_entries_and_ratio() {
        let strict = ZipSecurityLimits::strict();
        assert_eq!(strict.max_entries, 4_096);
        assert_eq!(strict.max_compression_ratio, 100);

        let custom = ZipSecurityLimits::new()
            .with_max_entries(2)
            .with_max_compression_ratio(50);
        let mut map = BTreeMap::new();
        map.insert("a.txt".to_owned(), b"1".to_vec());
        map.insert("b.txt".to_owned(), b"2".to_vec());
        map.insert("c.txt".to_owned(), b"3".to_vec());
        let zip = write_opc_zip(&map);
        assert!(matches!(
            read_opc_zip_with_limits(&zip, &custom),
            Err(OoxmlError::ZipLimitExceeded(_))
        ));

        // 200 KiB of zeros compresses > 100:1, rejected under strict ratio=100
        let bomb = build_single_zip("zeros.bin", &vec![0u8; 200 * 1024]);
        assert!(matches!(
            read_opc_zip_with_limits(&bomb, &strict),
            Err(OoxmlError::ZipLimitExceeded(_))
        ));
    }
}
