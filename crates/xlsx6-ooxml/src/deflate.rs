use std::fmt;

pub const DEFAULT_MAX_DEFLATE_OUTPUT_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeflateError {
    UnexpectedEof,
    InvalidBlockHeader,
    StoredLengthComplementMismatch,
    InvalidHuffmanTree,
    InvalidSymbol,
    BackrefOutOfBounds,
    OutputLimitExceeded,
}

impl fmt::Display for DeflateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeflateError::UnexpectedEof => write!(f, "unexpected end of DEFLATE bitstream"),
            DeflateError::InvalidBlockHeader => write!(f, "invalid RFC 1951 block type 3"),
            DeflateError::StoredLengthComplementMismatch => {
                write!(f, "stored block LEN and NLEN one's-complement mismatch")
            }
            DeflateError::InvalidHuffmanTree => write!(f, "oversubscribed or corrupt Huffman tree"),
            DeflateError::InvalidSymbol => write!(f, "unassigned Huffman code encountered"),
            DeflateError::BackrefOutOfBounds => {
                write!(f, "LZ77 back-reference distance exceeds output history")
            }
            DeflateError::OutputLimitExceeded => {
                write!(f, "DEFLATE decompressed output exceeds security limit")
            }
        }
    }
}

impl std::error::Error for DeflateError {}

/// 64-bit little-endian bitstream lookahead register refilling up to 7 bytes per reload.
struct BitReader64<'a> {
    src: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u32,
}

impl<'a> BitReader64<'a> {
    #[inline]
    fn new(src: &'a [u8]) -> Self {
        let mut r = Self {
            src,
            pos: 0,
            buf: 0,
            bits: 0,
        };
        r.refill();
        r
    }

    #[inline]
    fn refill(&mut self) {
        while self.bits <= 56 && self.pos < self.src.len() {
            self.buf |= (self.src[self.pos] as u64) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
    }

    #[inline]
    fn ensure(&mut self, n: u32) {
        if self.bits < n {
            self.refill();
        }
    }

    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, DeflateError> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure(n);
        if self.bits < n {
            return Err(DeflateError::UnexpectedEof);
        }
        let mask = (1u64 << n) - 1;
        let val = (self.buf & mask) as u32;
        self.buf >>= n;
        self.bits -= n;
        Ok(val)
    }

    #[inline]
    fn align_to_byte(&mut self) {
        let rem = self.bits & 7;
        self.buf >>= rem;
        self.bits -= rem;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, DeflateError> {
        self.align_to_byte();
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn copy_aligned_bytes(
        &mut self,
        len: usize,
        out: &mut Vec<u8>,
        max_output_bytes: usize,
    ) -> Result<(), DeflateError> {
        if out
            .len()
            .checked_add(len)
            .map_or(true, |next| next > max_output_bytes)
        {
            return Err(DeflateError::OutputLimitExceeded);
        }
        self.align_to_byte();
        let mut rem = len;
        while self.bits >= 8 && rem > 0 {
            out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.bits -= 8;
            rem -= 1;
        }
        if self
            .pos
            .checked_add(rem)
            .map_or(true, |end| end > self.src.len())
        {
            return Err(DeflateError::UnexpectedEof);
        }
        out.extend_from_slice(&self.src[self.pos..self.pos + rem]);
        self.pos += rem;
        self.refill();
        Ok(())
    }
}

const FAST_BITS: u32 = 9;
const FAST_SIZE: usize = 1 << FAST_BITS;
const FAST_MASK: u64 = (FAST_SIZE as u64) - 1;
const SUBTABLE_FLAG: u32 = 0x8000_0000;

/// Two-level canonical Huffman decoder using a flat 512-entry (`9`-bit) primary lookup table
/// and compact `<= 64`-entry overflow subtables for `10..=15`-bit codewords.
struct FastHuffTable {
    primary: [u32; FAST_SIZE],
    overflow: Vec<u32>,
}

#[inline]
const fn reverse_bits16(mut v: u16, len: u8) -> u16 {
    v = ((v & 0xAAAA) >> 1) | ((v & 0x5555) << 1);
    v = ((v & 0xCCCC) >> 2) | ((v & 0x3333) << 2);
    v = ((v & 0xF0F0) >> 4) | ((v & 0x0F0F) << 4);
    v = v.swap_bytes();
    v >> (16 - len)
}

impl FastHuffTable {
    fn build(code_lengths: &[u8]) -> Result<Self, DeflateError> {
        let mut bl_count = [0u16; 16];
        let mut max_bits = 0u8;
        let mut non_zero = 0usize;
        let mut single_sym = 0u16;

        for (sym, &len) in code_lengths.iter().enumerate() {
            if len > 15 {
                return Err(DeflateError::InvalidHuffmanTree);
            }
            if len > 0 {
                bl_count[len as usize] += 1;
                if len > max_bits {
                    max_bits = len;
                }
                non_zero += 1;
                single_sym = sym as u16;
            }
        }

        let mut primary = [0u32; FAST_SIZE];
        let mut overflow = Vec::new();

        if non_zero == 0 {
            return Ok(Self { primary, overflow });
        }
        if non_zero == 1 && max_bits == 1 {
            let entry = ((single_sym as u32) << 8) | 1u32;
            for slot in primary.iter_mut().step_by(2) {
                *slot = entry;
            }
            return Ok(Self { primary, overflow });
        }

        let mut left = 1i32;
        for &cnt in bl_count.iter().take(16).skip(1) {
            left <<= 1;
            left -= cnt as i32;
            if left < 0 {
                return Err(DeflateError::InvalidHuffmanTree);
            }
        }

        let mut next_code = [0u16; 16];
        let mut code = 0u16;
        for (bits, slot) in next_code.iter_mut().enumerate().take(16).skip(1) {
            code = (code + bl_count[bits - 1]) << 1;
            *slot = code;
        }

        let mut subtable_max_extra = [0u8; FAST_SIZE];
        let mut tmp_codes = Vec::with_capacity(non_zero);

        for (sym, &len) in code_lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let cw = next_code[len as usize];
            next_code[len as usize] += 1;
            let rev = reverse_bits16(cw, len);
            tmp_codes.push((sym as u16, len, rev));
            if len > FAST_BITS as u8 {
                let prefix = (rev as usize) & (FAST_SIZE - 1);
                let extra = len - (FAST_BITS as u8);
                if extra > subtable_max_extra[prefix] {
                    subtable_max_extra[prefix] = extra;
                }
            }
        }

        for prefix in 0..FAST_SIZE {
            let extra = subtable_max_extra[prefix];
            if extra > 0 {
                let base = overflow.len();
                let size = 1usize << extra;
                overflow.resize(base + size, 0);
                primary[prefix] = SUBTABLE_FLAG | ((base as u32) << 8) | (extra as u32);
            }
        }

        for (sym, len, rev) in tmp_codes {
            if (len as u32) <= FAST_BITS {
                let entry = ((sym as u32) << 8) | (len as u32);
                let step = 1usize << len;
                let mut idx = rev as usize;
                while idx < FAST_SIZE {
                    primary[idx] = entry;
                    idx += step;
                }
            } else {
                let prefix = (rev as usize) & (FAST_SIZE - 1);
                let hdr = primary[prefix];
                let base = ((hdr & !SUBTABLE_FLAG) >> 8) as usize;
                let max_extra = (hdr & 0xFF) as u8;
                let suffix = (rev >> FAST_BITS) as usize;
                let extra_len = len - (FAST_BITS as u8);
                let entry = ((sym as u32) << 8) | (len as u32);
                let step = 1usize << extra_len;
                let size = 1usize << max_extra;
                let mut idx = suffix;
                while idx < size {
                    overflow[base + idx] = entry;
                    idx += step;
                }
            }
        }

        Ok(Self { primary, overflow })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader64<'_>) -> Result<u16, DeflateError> {
        br.ensure(15);
        let idx = (br.buf & FAST_MASK) as usize;
        let mut entry = self.primary[idx];
        if (entry & SUBTABLE_FLAG) != 0 {
            let base = ((entry & !SUBTABLE_FLAG) >> 8) as usize;
            let extra_bits = entry & 0xFF;
            let sub_idx = ((br.buf >> FAST_BITS) & ((1u64 << extra_bits) - 1)) as usize;
            entry = self.overflow[base + sub_idx];
        }
        let len = entry & 0xFF;
        if len == 0 || br.bits < len {
            return Err(if len == 0 {
                DeflateError::InvalidSymbol
            } else {
                DeflateError::UnexpectedEof
            });
        }
        br.buf >>= len;
        br.bits -= len;
        Ok((entry >> 8) as u16)
    }
}

const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];

const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];

const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn build_fixed_tables() -> Result<(FastHuffTable, FastHuffTable), DeflateError> {
    let mut lit_lens = [0u8; 288];
    lit_lens[0..=143].fill(8);
    lit_lens[144..=255].fill(9);
    lit_lens[256..=279].fill(7);
    lit_lens[280..=287].fill(8);
    let dist_lens = [5u8; 32];
    Ok((
        FastHuffTable::build(&lit_lens)?,
        FastHuffTable::build(&dist_lens)?,
    ))
}

/// Decompresses a raw RFC 1951 DEFLATE stream using the default `128 MiB` output budget.
pub fn deflate_decompress(compressed: &[u8]) -> Result<Vec<u8>, DeflateError> {
    deflate_decompress_bounded(compressed, DEFAULT_MAX_DEFLATE_OUTPUT_BYTES)
}

/// Decompresses a raw RFC 1951 DEFLATE stream while enforcing a strict `max_output_bytes` ceiling mid-stream.
pub fn deflate_decompress_bounded(
    compressed: &[u8],
    max_output_bytes: usize,
) -> Result<Vec<u8>, DeflateError> {
    let mut br = BitReader64::new(compressed);
    let initial_cap = compressed
        .len()
        .saturating_mul(3)
        .max(256)
        .min(max_output_bytes)
        .min(4 * 1024 * 1024);
    let mut out = Vec::with_capacity(initial_cap);
    let mut fixed_cache: Option<(FastHuffTable, FastHuffTable)> = None;

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_aligned_u16()?;
                let nlen = br.read_aligned_u16()?;
                if len != !nlen {
                    return Err(DeflateError::StoredLengthComplementMismatch);
                }
                br.copy_aligned_bytes(len as usize, &mut out, max_output_bytes)?;
            }
            1 => {
                if fixed_cache.is_none() {
                    fixed_cache = Some(build_fixed_tables()?);
                }
                if let Some((lit_tab, dist_tab)) = &fixed_cache {
                    decode_huffman_block(&mut br, lit_tab, dist_tab, &mut out, max_output_bytes)?;
                }
            }
            2 => {
                let hlit = (br.read_bits(5)? as usize) + 257;
                let hdist = (br.read_bits(5)? as usize) + 1;
                let hclen = (br.read_bits(4)? as usize) + 4;

                let mut cl_lens = [0u8; 19];
                for i in 0..hclen {
                    cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                }
                let cl_tab = FastHuffTable::build(&cl_lens)?;

                let total_codes = hlit + hdist;
                let mut combined = Vec::with_capacity(total_codes);
                while combined.len() < total_codes {
                    let sym = cl_tab.decode(&mut br)?;
                    match sym {
                        0..=15 => combined.push(sym as u8),
                        16 => {
                            let prev = *combined.last().ok_or(DeflateError::InvalidHuffmanTree)?;
                            let rep = (br.read_bits(2)? as usize) + 3;
                            if combined.len() + rep > total_codes {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            combined.resize(combined.len() + rep, prev);
                        }
                        17 => {
                            let rep = (br.read_bits(3)? as usize) + 3;
                            if combined.len() + rep > total_codes {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            combined.resize(combined.len() + rep, 0);
                        }
                        18 => {
                            let rep = (br.read_bits(7)? as usize) + 11;
                            if combined.len() + rep > total_codes {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            combined.resize(combined.len() + rep, 0);
                        }
                        _ => return Err(DeflateError::InvalidHuffmanTree),
                    }
                }

                let lit_tab = FastHuffTable::build(&combined[..hlit])?;
                let dist_tab = FastHuffTable::build(&combined[hlit..])?;
                decode_huffman_block(&mut br, &lit_tab, &dist_tab, &mut out, max_output_bytes)?;
            }
            _ => return Err(DeflateError::InvalidBlockHeader),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

fn decode_huffman_block(
    br: &mut BitReader64<'_>,
    lit_tab: &FastHuffTable,
    dist_tab: &FastHuffTable,
    out: &mut Vec<u8>,
    max_output_bytes: usize,
) -> Result<(), DeflateError> {
    loop {
        let sym = lit_tab.decode(br)?;
        if sym < 256 {
            if out.len() >= max_output_bytes {
                return Err(DeflateError::OutputLimitExceeded);
            }
            out.push(sym as u8);
        } else if sym == 256 {
            break;
        } else if sym <= 285 {
            let l_idx = (sym - 257) as usize;
            let extra_l = LEN_EXTRA[l_idx] as u32;
            let length = (LEN_BASE[l_idx] as usize) + (br.read_bits(extra_l)? as usize);

            let d_sym = dist_tab.decode(br)? as usize;
            if d_sym >= 30 {
                return Err(DeflateError::InvalidSymbol);
            }
            let extra_d = DIST_EXTRA[d_sym] as u32;
            let distance = (DIST_BASE[d_sym] as usize) + (br.read_bits(extra_d)? as usize);

            if distance == 0 || distance > out.len() {
                return Err(DeflateError::BackrefOutOfBounds);
            }
            if out
                .len()
                .checked_add(length)
                .map_or(true, |next| next > max_output_bytes)
            {
                return Err(DeflateError::OutputLimitExceeded);
            }
            if distance >= length {
                let start = out.len() - distance;
                out.extend_from_within(start..start + length);
            } else {
                for _ in 0..length {
                    let b = out[out.len() - distance];
                    out.push(b);
                }
            }
        } else {
            return Err(DeflateError::InvalidSymbol);
        }
    }
    Ok(())
}

struct BitWriter64 {
    out: Vec<u8>,
    buf: u64,
    bits: u32,
}

impl BitWriter64 {
    fn with_capacity(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
            buf: 0,
            bits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u32, n: u32) {
        if n == 0 {
            return;
        }
        self.buf |= ((val as u64) & ((1u64 << n) - 1)) << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

#[inline]
fn fixed_lit_code(sym: u16) -> (u32, u32) {
    match sym {
        0..=143 => (reverse_bits16(0x30 + sym, 8) as u32, 8),
        144..=255 => (reverse_bits16(0x190 + (sym - 144), 9) as u32, 9),
        256..=279 => (reverse_bits16(sym - 256, 7) as u32, 7),
        _ => (reverse_bits16(0xC0 + (sym - 280), 8) as u32, 8),
    }
}

#[inline]
fn fixed_dist_code(sym: u16) -> (u32, u32) {
    (reverse_bits16(sym, 5) as u32, 5)
}

#[inline]
fn encode_len(length: usize) -> (u16, u8, u32) {
    if length == 258 {
        return (285, 0, 0);
    }
    let mut idx = 0usize;
    while idx + 1 < 28 && (LEN_BASE[idx + 1] as usize) <= length {
        idx += 1;
    }
    let extra_bits = LEN_EXTRA[idx];
    let extra_val = (length - (LEN_BASE[idx] as usize)) as u32;
    ((257 + idx) as u16, extra_bits, extra_val)
}

#[inline]
fn encode_dist(dist: usize) -> (u16, u8, u32) {
    let mut idx = 0usize;
    while idx + 1 < 30 && (DIST_BASE[idx + 1] as usize) <= dist {
        idx += 1;
    }
    let extra_bits = DIST_EXTRA[idx];
    let extra_val = (dist - (DIST_BASE[idx] as usize)) as u32;
    (idx as u16, extra_bits, extra_val)
}

#[inline]
fn hash3(data: &[u8], pos: usize) -> usize {
    let v = (data[pos] as u32) | ((data[pos + 1] as u32) << 8) | ((data[pos + 2] as u32) << 16);
    ((v.wrapping_mul(0x1E35_A7BD)) >> 17) as usize
}

/// Compresses raw bytes into an RFC 1951 DEFLATE stream using a 32 KiB sliding-window LZ77
/// 15-bit hash-chain matcher and Fixed Canonical Huffman codes (Block Type 1).
pub fn deflate_compress(input: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter64::with_capacity(input.len() / 2 + 16);
    bw.write_bits(1, 1);
    bw.write_bits(1, 2);

    if input.len() < 3 {
        for &b in input {
            let (cw, cl) = fixed_lit_code(b as u16);
            bw.write_bits(cw, cl);
        }
        let (ecw, ecl) = fixed_lit_code(256);
        bw.write_bits(ecw, ecl);
        return bw.finish();
    }

    const HASH_SIZE: usize = 1 << 15;
    const WINDOW_SIZE: usize = 32_768;
    const WINDOW_MASK: usize = WINDOW_SIZE - 1;
    const MAX_CHAIN: usize = 24;

    let mut head = vec![usize::MAX; HASH_SIZE];
    let mut prev = vec![usize::MAX; WINDOW_SIZE];

    let mut pos = 0usize;
    let end = input.len();

    while pos < end {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;

        if pos + 3 <= end {
            let h = hash3(input, pos);
            let mut cand = head[h];
            head[h] = pos;
            prev[pos & WINDOW_MASK] = cand;

            let max_len = (end - pos).min(258);
            let mut steps = 0usize;

            while cand != usize::MAX && pos - cand <= WINDOW_SIZE && steps < MAX_CHAIN {
                if input[cand + best_len] == input[pos + best_len]
                    && input[cand..cand + 3] == input[pos..pos + 3]
                {
                    let mut l = 3usize;
                    while l < max_len && input[cand + l] == input[pos + l] {
                        l += 1;
                    }
                    if l > best_len {
                        best_len = l;
                        best_dist = pos - cand;
                        if best_len == max_len {
                            break;
                        }
                    }
                }
                cand = prev[cand & WINDOW_MASK];
                steps += 1;
            }
        }

        if best_len >= 4 || (best_len == 3 && best_dist <= 4096) {
            let (lsym, lextra_b, lextra_v) = encode_len(best_len);
            let (lcw, lcl) = fixed_lit_code(lsym);
            bw.write_bits(lcw, lcl);
            bw.write_bits(lextra_v, lextra_b as u32);

            let (dsym, dextra_b, dextra_v) = encode_dist(best_dist);
            let (dcw, dcl) = fixed_dist_code(dsym);
            bw.write_bits(dcw, dcl);
            bw.write_bits(dextra_v, dextra_b as u32);

            let advance_end = (pos + best_len).min(end);
            pos += 1;
            while pos < advance_end {
                if pos + 3 <= end {
                    let h = hash3(input, pos);
                    prev[pos & WINDOW_MASK] = head[h];
                    head[h] = pos;
                }
                pos += 1;
            }
        } else {
            let (cw, cl) = fixed_lit_code(input[pos] as u16);
            bw.write_bits(cw, cl);
            pos += 1;
        }
    }

    let (ecw, ecl) = fixed_lit_code(256);
    bw.write_bits(ecw, ecl);
    bw.finish()
}
