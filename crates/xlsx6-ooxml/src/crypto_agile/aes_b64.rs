use super::*;

// ---------------------------------------------------------------------------
// FIPS-197 AES-128 / AES-192 / AES-256 Block Cipher + CBC Mode + PKCS#7 Padding
// ---------------------------------------------------------------------------

pub(super) const AES_SBOX: [u8; 256] = [
    0x63, 0x7C, 0x77, 0x7B, 0xF2, 0x6B, 0x6F, 0xC5, 0x30, 0x01, 0x67, 0x2B, 0xFE, 0xD7, 0xAB, 0x76,
    0xCA, 0x82, 0xC9, 0x7D, 0xFA, 0x59, 0x47, 0xF0, 0xAD, 0xD4, 0xA2, 0xAF, 0x9C, 0xA4, 0x72, 0xC0,
    0xB7, 0xFD, 0x93, 0x26, 0x36, 0x3F, 0xF7, 0xCC, 0x34, 0xA5, 0xE5, 0xF1, 0x71, 0xD8, 0x31, 0x15,
    0x04, 0xC7, 0x23, 0xC3, 0x18, 0x96, 0x05, 0x9A, 0x07, 0x12, 0x80, 0xE2, 0xEB, 0x27, 0xB2, 0x75,
    0x09, 0x83, 0x2C, 0x1A, 0x1B, 0x6E, 0x5A, 0xA0, 0x52, 0x3B, 0xD6, 0xB3, 0x29, 0xE3, 0x2F, 0x84,
    0x53, 0xD1, 0x00, 0xED, 0x20, 0xFC, 0xB1, 0x5B, 0x6A, 0xCB, 0xBE, 0x39, 0x4A, 0x4C, 0x58, 0xCF,
    0xD0, 0xEF, 0xAA, 0xFB, 0x43, 0x4D, 0x33, 0x85, 0x45, 0xF9, 0x02, 0x7F, 0x50, 0x3C, 0x9F, 0xA8,
    0x51, 0xA3, 0x40, 0x8F, 0x92, 0x9D, 0x38, 0xF5, 0xBC, 0xB6, 0xDA, 0x21, 0x10, 0xFF, 0xF3, 0xD2,
    0xCD, 0x0C, 0x13, 0xEC, 0x5F, 0x97, 0x44, 0x17, 0xC4, 0xA7, 0x7E, 0x3D, 0x64, 0x5D, 0x19, 0x73,
    0x60, 0x81, 0x4F, 0xDC, 0x22, 0x2A, 0x90, 0x88, 0x46, 0xEE, 0xB8, 0x14, 0xDE, 0x5E, 0x0B, 0xDB,
    0xE0, 0x32, 0x3A, 0x0A, 0x49, 0x06, 0x24, 0x5C, 0xC2, 0xD3, 0xAC, 0x62, 0x91, 0x95, 0xE4, 0x79,
    0xE7, 0xC8, 0x37, 0x6D, 0x8D, 0xD5, 0x4E, 0xA9, 0x6C, 0x56, 0xF4, 0xEA, 0x65, 0x7A, 0xAE, 0x08,
    0xBA, 0x78, 0x25, 0x2E, 0x1C, 0xA6, 0xB4, 0xC6, 0xE8, 0xDD, 0x74, 0x1F, 0x4B, 0xBD, 0x8B, 0x8A,
    0x70, 0x3E, 0xB5, 0x66, 0x48, 0x03, 0xF6, 0x0E, 0x61, 0x35, 0x57, 0xB9, 0x86, 0xC1, 0x1D, 0x9E,
    0xE1, 0xF8, 0x98, 0x11, 0x69, 0xD9, 0x8E, 0x94, 0x9B, 0x1E, 0x87, 0xE9, 0xCE, 0x55, 0x28, 0xDF,
    0x8C, 0xA1, 0x89, 0x0D, 0xBF, 0xE6, 0x42, 0x68, 0x41, 0x99, 0x2D, 0x0F, 0xB0, 0x54, 0xBB, 0x16,
];

pub(super) const AES_INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6A, 0xD5, 0x30, 0x36, 0xA5, 0x38, 0xBF, 0x40, 0xA3, 0x9E, 0x81, 0xF3, 0xD7, 0xFB,
    0x7C, 0xE3, 0x39, 0x82, 0x9B, 0x2F, 0xFF, 0x87, 0x34, 0x8E, 0x43, 0x44, 0xC4, 0xDE, 0xE9, 0xCB,
    0x54, 0x7B, 0x94, 0x32, 0xA6, 0xC2, 0x23, 0x3D, 0xEE, 0x4C, 0x95, 0x0B, 0x42, 0xFA, 0xC3, 0x4E,
    0x08, 0x2E, 0xA1, 0x66, 0x28, 0xD9, 0x24, 0xB2, 0x76, 0x5B, 0xA2, 0x49, 0x6D, 0x8B, 0xD1, 0x25,
    0x72, 0xF8, 0xF6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xD4, 0xA4, 0x5C, 0xCC, 0x5D, 0x65, 0xB6, 0x92,
    0x6C, 0x70, 0x48, 0x50, 0xFD, 0xED, 0xB9, 0xDA, 0x5E, 0x15, 0x46, 0x57, 0xA7, 0x8D, 0x9D, 0x84,
    0x90, 0xD8, 0xAB, 0x00, 0x8C, 0xBC, 0xD3, 0x0A, 0xF7, 0xE4, 0x58, 0x05, 0xB8, 0xB3, 0x45, 0x06,
    0xD0, 0x2C, 0x1E, 0x8F, 0xCA, 0x3F, 0x0F, 0x02, 0xC1, 0xAF, 0xBD, 0x03, 0x01, 0x13, 0x8A, 0x6B,
    0x3A, 0x91, 0x11, 0x41, 0x4F, 0x67, 0xDC, 0xEA, 0x97, 0xF2, 0xCF, 0xCE, 0xF0, 0xB4, 0xE6, 0x73,
    0x96, 0xAC, 0x74, 0x22, 0xE7, 0xAD, 0x35, 0x85, 0xE2, 0xF9, 0x37, 0xE8, 0x1C, 0x75, 0xDF, 0x6E,
    0x47, 0xF1, 0x1A, 0x71, 0x1D, 0x29, 0xC5, 0x89, 0x6F, 0xB7, 0x62, 0x0E, 0xAA, 0x18, 0xBE, 0x1B,
    0xFC, 0x56, 0x3E, 0x4B, 0xC6, 0xD2, 0x79, 0x20, 0x9A, 0xDB, 0xC0, 0xFE, 0x78, 0xCD, 0x5A, 0xF4,
    0x1F, 0xDD, 0xA8, 0x33, 0x88, 0x07, 0xC7, 0x31, 0xB1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xEC, 0x5F,
    0x60, 0x51, 0x7F, 0xA9, 0x19, 0xB5, 0x4A, 0x0D, 0x2D, 0xE5, 0x7A, 0x9F, 0x93, 0xC9, 0x9C, 0xEF,
    0xA0, 0xE0, 0x3B, 0x4D, 0xAE, 0x2A, 0xF5, 0xB0, 0xC8, 0xEB, 0xBB, 0x3C, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2B, 0x04, 0x7E, 0xBA, 0x77, 0xD6, 0x26, 0xE1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0C, 0x7D,
];

pub(super) const AES_RCON: [u8; 11] = [
    0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1B, 0x36,
];

/// Multiplication by `x` (`0x02`) in GF(2^8) modulo `x^8 + x^4 + x^3 + x + 1` (`0x11B`).
#[inline]
pub(super) const fn gf_xtime(x: u8) -> u8 {
    let hi = (x >> 7) & 1;
    (x << 1) ^ (hi.wrapping_neg() & 0x1B)
}

#[inline]
pub(super) const fn gf_mul2(x: u8) -> u8 {
    gf_xtime(x)
}

#[inline]
pub(super) const fn gf_mul3(x: u8) -> u8 {
    gf_xtime(x) ^ x
}

#[inline]
pub(super) const fn gf_mul4(x: u8) -> u8 {
    gf_xtime(gf_xtime(x))
}

#[inline]
pub(super) const fn gf_mul8(x: u8) -> u8 {
    gf_xtime(gf_mul4(x))
}

#[inline]
pub(super) const fn gf_mul9(x: u8) -> u8 {
    gf_mul8(x) ^ x
}

#[inline]
pub(super) const fn gf_mul11(x: u8) -> u8 {
    gf_mul8(x) ^ gf_mul2(x) ^ x
}

#[inline]
pub(super) const fn gf_mul13(x: u8) -> u8 {
    gf_mul8(x) ^ gf_mul4(x) ^ x
}

#[inline]
pub(super) const fn gf_mul14(x: u8) -> u8 {
    gf_mul8(x) ^ gf_mul4(x) ^ gf_mul2(x)
}

/// Expanded FIPS-197 AES key schedule supporting AES-128 (10 rounds), AES-192 (12 rounds),
/// and AES-256 (14 rounds).
#[derive(Clone)]
pub struct AesKey {
    round_keys: [[u8; 16]; 15],
    rounds: usize,
}

impl Drop for AesKey {
    fn drop(&mut self) {
        for rk in &mut self.round_keys {
            zeroize_bytes(rk);
        }
    }
}

impl fmt::Debug for AesKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AesKey(rounds={}, key=[REDACTED])", self.rounds)
    }
}

impl AesKey {
    /// Expands a 16-byte (AES-128), 24-byte (AES-192), or 32-byte (AES-256) key.
    pub fn new(key: &[u8]) -> Result<Self, CryptoError> {
        let (nk, nr) = match key.len() {
            16 => (4usize, 10usize),
            24 => (6usize, 12usize),
            32 => (8usize, 14usize),
            other => return Err(CryptoError::InvalidKeyLength(other)),
        };

        let total_words = 4 * (nr + 1);
        let mut w = [[0u8; 4]; 60];
        for i in 0..nk {
            w[i] = [key[i * 4], key[i * 4 + 1], key[i * 4 + 2], key[i * 4 + 3]];
        }

        for i in nk..total_words {
            let mut temp = w[i - 1];
            if i % nk == 0 {
                // RotWord + SubWord + Rcon
                temp = [
                    AES_SBOX[temp[1] as usize] ^ AES_RCON[i / nk],
                    AES_SBOX[temp[2] as usize],
                    AES_SBOX[temp[3] as usize],
                    AES_SBOX[temp[0] as usize],
                ];
            } else if nk > 6 && i % nk == 4 {
                // Additional SubWord step for AES-256
                temp = [
                    AES_SBOX[temp[0] as usize],
                    AES_SBOX[temp[1] as usize],
                    AES_SBOX[temp[2] as usize],
                    AES_SBOX[temp[3] as usize],
                ];
            }
            let prev = w[i - nk];
            w[i] = [
                prev[0] ^ temp[0],
                prev[1] ^ temp[1],
                prev[2] ^ temp[2],
                prev[3] ^ temp[3],
            ];
        }

        let mut round_keys = [[0u8; 16]; 15];
        for r in 0..=nr {
            for c in 0..4 {
                let word = w[r * 4 + c];
                round_keys[r][c * 4] = word[0];
                round_keys[r][c * 4 + 1] = word[1];
                round_keys[r][c * 4 + 2] = word[2];
                round_keys[r][c * 4 + 3] = word[3];
            }
        }
        for word in &mut w {
            zeroize_bytes(word);
        }

        Ok(Self {
            round_keys,
            rounds: nr,
        })
    }

    #[inline]
    pub const fn rounds(&self) -> usize {
        self.rounds
    }

    /// Encrypts a single 16-byte block per FIPS-197 Section 5.1.
    pub fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        add_round_key(&mut s, &self.round_keys[0]);

        for rk in &self.round_keys[1..self.rounds] {
            sub_bytes(&mut s);
            shift_rows(&mut s);
            mix_columns(&mut s);
            add_round_key(&mut s, rk);
        }

        sub_bytes(&mut s);
        shift_rows(&mut s);
        add_round_key(&mut s, &self.round_keys[self.rounds]);
        s
    }

    /// Decrypts a single 16-byte block per FIPS-197 Section 5.3.
    pub fn decrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        add_round_key(&mut s, &self.round_keys[self.rounds]);

        for rk in self.round_keys[1..self.rounds].iter().rev() {
            inv_shift_rows(&mut s);
            inv_sub_bytes(&mut s);
            add_round_key(&mut s, rk);
            inv_mix_columns(&mut s);
        }

        inv_shift_rows(&mut s);
        inv_sub_bytes(&mut s);
        add_round_key(&mut s, &self.round_keys[0]);
        s
    }
}

#[inline]
pub(super) fn add_round_key(state: &mut [u8; 16], rk: &[u8; 16]) {
    for i in 0..16 {
        state[i] ^= rk[i];
    }
}

#[inline]
pub(super) fn sub_bytes(state: &mut [u8; 16]) {
    for b in state.iter_mut() {
        *b = AES_SBOX[*b as usize];
    }
}

#[inline]
pub(super) fn inv_sub_bytes(state: &mut [u8; 16]) {
    for b in state.iter_mut() {
        *b = AES_INV_SBOX[*b as usize];
    }
}

#[inline]
pub(super) fn shift_rows(s: &mut [u8; 16]) {
    // Row 1: left by 1 (indices 1, 5, 9, 13)
    let t = s[1];
    s[1] = s[5];
    s[5] = s[9];
    s[9] = s[13];
    s[13] = t;
    // Row 2: left by 2 (indices 2, 6, 10, 14)
    s.swap(2, 10);
    s.swap(6, 14);
    // Row 3: left by 3 == right by 1 (indices 3, 7, 11, 15)
    let t = s[15];
    s[15] = s[11];
    s[11] = s[7];
    s[7] = s[3];
    s[3] = t;
}

#[inline]
pub(super) fn inv_shift_rows(s: &mut [u8; 16]) {
    // Row 1: right by 1
    let t = s[13];
    s[13] = s[9];
    s[9] = s[5];
    s[5] = s[1];
    s[1] = t;
    // Row 2: right by 2
    s.swap(2, 10);
    s.swap(6, 14);
    // Row 3: right by 3 == left by 1
    let t = s[3];
    s[3] = s[7];
    s[7] = s[11];
    s[11] = s[15];
    s[15] = t;
}

#[inline]
pub(super) fn mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = c * 4;
        let a0 = s[i];
        let a1 = s[i + 1];
        let a2 = s[i + 2];
        let a3 = s[i + 3];
        s[i] = gf_mul2(a0) ^ gf_mul3(a1) ^ a2 ^ a3;
        s[i + 1] = a0 ^ gf_mul2(a1) ^ gf_mul3(a2) ^ a3;
        s[i + 2] = a0 ^ a1 ^ gf_mul2(a2) ^ gf_mul3(a3);
        s[i + 3] = gf_mul3(a0) ^ a1 ^ a2 ^ gf_mul2(a3);
    }
}

#[inline]
pub(super) fn inv_mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = c * 4;
        let a0 = s[i];
        let a1 = s[i + 1];
        let a2 = s[i + 2];
        let a3 = s[i + 3];
        s[i] = gf_mul14(a0) ^ gf_mul11(a1) ^ gf_mul13(a2) ^ gf_mul9(a3);
        s[i + 1] = gf_mul9(a0) ^ gf_mul14(a1) ^ gf_mul11(a2) ^ gf_mul13(a3);
        s[i + 2] = gf_mul13(a0) ^ gf_mul9(a1) ^ gf_mul14(a2) ^ gf_mul11(a3);
        s[i + 3] = gf_mul11(a0) ^ gf_mul13(a1) ^ gf_mul9(a2) ^ gf_mul14(a3);
    }
}

/// AES-CBC encryption over block-aligned input (`plaintext.len() % 16 == 0`).
pub fn aes_cbc_encrypt_blocks(
    key: &AesKey,
    iv: &[u8; 16],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if plaintext.len() % 16 != 0 {
        return Err(CryptoError::InvalidBlockLength(plaintext.len()));
    }
    let mut out = Vec::with_capacity(plaintext.len());
    let mut prev = *iv;
    for chunk in plaintext.chunks_exact(16) {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let ct = key.encrypt_block(&block);
        out.extend_from_slice(&ct);
        prev = ct;
    }
    Ok(out)
}

/// AES-CBC decryption over block-aligned ciphertext (`ciphertext.len() % 16 == 0`).
pub fn aes_cbc_decrypt_blocks(
    key: &AesKey,
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if ciphertext.len() % 16 != 0 {
        return Err(CryptoError::InvalidBlockLength(ciphertext.len()));
    }
    let mut out = Vec::with_capacity(ciphertext.len());
    let mut prev = *iv;
    for chunk in ciphertext.chunks_exact(16) {
        let mut ct_block = [0u8; 16];
        ct_block.copy_from_slice(chunk);
        let dec = key.decrypt_block(&ct_block);
        let mut pt = [0u8; 16];
        for i in 0..16 {
            pt[i] = dec[i] ^ prev[i];
        }
        out.extend_from_slice(&pt);
        prev = ct_block;
    }
    Ok(out)
}

/// AES-CBC encryption with RFC 5652 PKCS#7 padding.
pub fn aes_cbc_encrypt_pkcs7(
    key: &AesKey,
    iv: &[u8; 16],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let pad_len = 16 - (plaintext.len() % 16);
    let mut padded = Vec::with_capacity(plaintext.len() + pad_len);
    padded.extend_from_slice(plaintext);
    padded.resize(plaintext.len() + pad_len, pad_len as u8);
    let res = aes_cbc_encrypt_blocks(key, iv, &padded);
    zeroize_bytes(&mut padded);
    res
}

/// AES-CBC decryption with constant-time RFC 5652 PKCS#7 padding validation.
pub fn aes_cbc_decrypt_pkcs7(
    key: &AesKey,
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(CryptoError::InvalidBlockLength(ciphertext.len()));
    }
    let mut plain = aes_cbc_decrypt_blocks(key, iv, ciphertext)?;
    let last_block_start = plain.len() - 16;
    let pad_byte = plain[plain.len() - 1];
    let pad_len = pad_byte as usize;

    // Constant-time validation across the entire final 16-byte block
    let valid_range = u8::from((1..=16).contains(&pad_len));
    let mut mismatch = 0u8;
    for i in 0..16usize {
        let in_pad = u8::from(i >= 16usize.saturating_sub(pad_len));
        let b = plain[last_block_start + i];
        mismatch |= in_pad.wrapping_neg() & (b ^ pad_byte);
    }
    if valid_range == 0 || std::hint::black_box(mismatch) != 0 {
        zeroize_bytes(&mut plain);
        return Err(CryptoError::InvalidPkcs7Padding);
    }
    plain.truncate(plain.len() - pad_len);
    Ok(plain)
}

/// Zero-pads `data` to the next multiple of `block_size` (used by MS-OFFCRYPTO Agile).
pub(super) fn zero_pad_to_block(data: &[u8], block_size: usize) -> Vec<u8> {
    if block_size == 0 {
        return data.to_vec();
    }
    let rem = data.len() % block_size;
    let target = if rem == 0 {
        data.len()
    } else {
        data.len() + (block_size - rem)
    };
    let mut out = Vec::with_capacity(target);
    out.extend_from_slice(data);
    out.resize(target, 0);
    out
}

// ---------------------------------------------------------------------------
// Pure-Rust RFC 4648 Base64 Codec
// ---------------------------------------------------------------------------

pub(super) const B64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes raw bytes into standard RFC 4648 Base64 with `=` padding.
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for c in &mut chunks {
        let v = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        out.push(B64_ALPHABET[((v >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((v >> 12) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((v >> 6) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[(v & 0x3F) as usize] as char);
    }
    let rem = chunks.remainder();
    if rem.len() == 1 {
        let v = (rem[0] as u32) << 16;
        out.push(B64_ALPHABET[((v >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((v >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let v = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(B64_ALPHABET[((v >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((v >> 12) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((v >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

/// Decodes RFC 4648 Base64 (ignoring ASCII whitespace inside XML attribute values).
pub fn base64_decode(input: &str) -> Result<Vec<u8>, CryptoError> {
    let mut vals = Vec::with_capacity(input.len());
    let mut pad_count = 0usize;
    let mut saw_pad = false;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            saw_pad = true;
            pad_count += 1;
            continue;
        }
        if saw_pad {
            return Err(CryptoError::InvalidBase64("data after '=' padding"));
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(CryptoError::InvalidBase64("invalid character")),
        };
        vals.push(v);
    }

    if pad_count > 2 || (vals.len() + pad_count) % 4 != 0 {
        return Err(CryptoError::InvalidBase64("invalid padded length"));
    }

    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    let mut i = 0usize;
    while i + 4 <= vals.len() {
        let n = ((vals[i] as u32) << 18)
            | ((vals[i + 1] as u32) << 12)
            | ((vals[i + 2] as u32) << 6)
            | (vals[i + 3] as u32);
        out.push((n >> 16) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
        out.push((n & 0xFF) as u8);
        i += 4;
    }
    let rem = vals.len() - i;
    if rem == 2 {
        let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12);
        out.push((n >> 16) as u8);
    } else if rem == 3 {
        let n =
            ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12) | ((vals[i + 2] as u32) << 6);
        out.push((n >> 16) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
    } else if rem == 1 {
        return Err(CryptoError::InvalidBase64("dangling single base64 quantum"));
    }
    Ok(out)
}
