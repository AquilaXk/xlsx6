//! Pure-Rust `#![forbid(unsafe_code)]` ECMA-376 / MS-OFFCRYPTO Agile Encryption engine.
//!
//! Zero external dependencies. Implements:
//! - FIPS 180-4 / RFC 6234 SHA-256, SHA-384, SHA-512 (plus SHA-1 for legacy Agile profiles)
//! - RFC 2104 HMAC-SHA256 / HMAC-SHA512 with constant-time verification
//! - FIPS-197 AES-128 / AES-192 / AES-256 block cipher, CBC mode, PKCS#7 & zero padding
//! - RFC 4648 Base64 codec
//! - MS-OFFCRYPTO Agile `EncryptionInfo` binary header + XML parser & canonical builder
//! - Spin-count UTF-16LE password KDF (`H_n = H(iter_le32 || H_{n-1})`), verifier check,
//!   secret-key unwrap/wrap, 4096-byte `EncryptedPackage` segment encryptor/decryptor,
//!   and HMAC data-integrity verification
//! - Pure-Rust OLE2 MS-CFB v3 container writer/reader for `EncryptionInfo` + `EncryptedPackage`

use std::fmt;

use crate::xml_reader::{iter_xml_attrs, XmlEvent, XmlTokenReader};
use crate::zip_opc::OLE2_CFB_MAGIC;

// ---------------------------------------------------------------------------
// Constants, Limits & Error Types
// ---------------------------------------------------------------------------

/// MS-OFFCRYPTO Agile EncryptionInfo version header (`4.4`, flags `0x0000_0040`).
pub const AGILE_VERSION_MAJOR: u16 = 4;
pub const AGILE_VERSION_MINOR: u16 = 4;
pub const AGILE_FLAGS: u32 = 0x0000_0040;

/// Segment size for `EncryptedPackage` stream encryption/decryption (4096 bytes per spec).
pub const ENCRYPTED_PACKAGE_SEGMENT_SIZE: usize = 4096;

/// MS-OFFCRYPTO Agile fixed 8-byte block keys (Section 2.3.4.11 & 2.3.4.13).
pub const BLOCK_KEY_VERIFIER_HASH_INPUT: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
pub const BLOCK_KEY_VERIFIER_HASH_VALUE: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
pub const BLOCK_KEY_ENCRYPTED_KEY_VALUE: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
pub const BLOCK_KEY_HMAC_KEY: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
pub const BLOCK_KEY_HMAC_VALUE: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

/// Fail-Closed security bounds preventing DoS on untrusted encrypted OOXML inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgileCryptoLimits {
    /// Maximum allowed KDF `spinCount` (default 10,000,000).
    pub max_spin_count: u32,
    /// Maximum allowed `EncryptionInfo` XML byte length (default 256 KiB).
    pub max_info_xml_bytes: usize,
    /// Maximum allowed decrypted `EncryptedPackage` byte length (default 512 MiB).
    pub max_plaintext_bytes: usize,
    /// Maximum allowed XML nesting depth in `EncryptionInfo`.
    pub max_xml_depth: usize,
}

impl Default for AgileCryptoLimits {
    fn default() -> Self {
        Self {
            max_spin_count: 10_000_000,
            max_info_xml_bytes: 256 * 1024,
            max_plaintext_bytes: 512 * 1024 * 1024,
            max_xml_depth: 32,
        }
    }
}

/// Fail-Closed errors returned by cryptographic and MS-OFFCRYPTO Agile operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    InvalidKeyLength(usize),
    InvalidBlockLength(usize),
    InvalidIvLength(usize),
    InvalidPkcs7Padding,
    InvalidBase64(&'static str),
    InvalidEncryptionInfoHeader(&'static str),
    MalformedEncryptionInfoXml(&'static str),
    UnsupportedAlgorithm(&'static str),
    SecurityLimitExceeded(&'static str),
    WrongPassword,
    IntegrityCheckFailed,
    TruncatedEncryptedPackage,
    InvalidOle2Container(&'static str),
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CryptoError::InvalidKeyLength(n) => write!(f, "invalid AES key length: {} bytes", n),
            CryptoError::InvalidBlockLength(n) => {
                write!(
                    f,
                    "input length {} is not a multiple of 16-byte AES block",
                    n
                )
            }
            CryptoError::InvalidIvLength(n) => write!(f, "invalid IV length: {} bytes", n),
            CryptoError::InvalidPkcs7Padding => write!(f, "invalid PKCS#7 padding"),
            CryptoError::InvalidBase64(m) => write!(f, "invalid Base64: {}", m),
            CryptoError::InvalidEncryptionInfoHeader(m) => {
                write!(f, "invalid EncryptionInfo header: {}", m)
            }
            CryptoError::MalformedEncryptionInfoXml(m) => {
                write!(f, "malformed EncryptionInfo XML: {}", m)
            }
            CryptoError::UnsupportedAlgorithm(m) => write!(f, "unsupported algorithm: {}", m),
            CryptoError::SecurityLimitExceeded(m) => write!(f, "security limit exceeded: {}", m),
            CryptoError::WrongPassword => write!(f, "password verification failed"),
            CryptoError::IntegrityCheckFailed => {
                write!(f, "HMAC data integrity verification failed")
            }
            CryptoError::TruncatedEncryptedPackage => {
                write!(f, "truncated EncryptedPackage stream")
            }
            CryptoError::InvalidOle2Container(m) => write!(f, "invalid OLE2 CFB container: {}", m),
        }
    }
}

impl std::error::Error for CryptoError {}

/// Constant-time byte slice equality preventing timing side-channels on MAC/verifier comparison.
#[inline]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// Scrubs sensitive key/password buffers deterministically under `#![forbid(unsafe_code)]`.
#[inline]
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        *b = 0;
    }
    std::hint::black_box(buf);
}

// ---------------------------------------------------------------------------
// FIPS 180-4 / RFC 6234 Cryptographic Hash Functions: SHA-1, SHA-256, SHA-384, SHA-512
// ---------------------------------------------------------------------------

/// Supported hash algorithms for MS-OFFCRYPTO Agile encryption.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl HashAlgorithm {
    pub fn from_xml_name(name: &str) -> Result<Self, CryptoError> {
        match name.trim().to_ascii_uppercase().as_str() {
            "SHA1" | "SHA-1" => Ok(HashAlgorithm::Sha1),
            "SHA256" | "SHA-256" => Ok(HashAlgorithm::Sha256),
            "SHA384" | "SHA-384" => Ok(HashAlgorithm::Sha384),
            "SHA512" | "SHA-512" => Ok(HashAlgorithm::Sha512),
            _ => Err(CryptoError::UnsupportedAlgorithm(
                "unsupported hashAlgorithm",
            )),
        }
    }

    pub const fn xml_name(self) -> &'static str {
        match self {
            HashAlgorithm::Sha1 => "SHA1",
            HashAlgorithm::Sha256 => "SHA256",
            HashAlgorithm::Sha384 => "SHA384",
            HashAlgorithm::Sha512 => "SHA512",
        }
    }

    pub const fn digest_len(self) -> usize {
        match self {
            HashAlgorithm::Sha1 => 20,
            HashAlgorithm::Sha256 => 32,
            HashAlgorithm::Sha384 => 48,
            HashAlgorithm::Sha512 => 64,
        }
    }

    pub const fn block_len(self) -> usize {
        match self {
            HashAlgorithm::Sha1 | HashAlgorithm::Sha256 => 64,
            HashAlgorithm::Sha384 | HashAlgorithm::Sha512 => 128,
        }
    }

    /// Computes `H(data)`.
    pub fn hash(self, data: &[u8]) -> Vec<u8> {
        match self {
            HashAlgorithm::Sha1 => Sha1::digest(data).to_vec(),
            HashAlgorithm::Sha256 => Sha256::digest(data).to_vec(),
            HashAlgorithm::Sha384 => Sha384::digest(data).to_vec(),
            HashAlgorithm::Sha512 => Sha512::digest(data).to_vec(),
        }
    }

    /// Computes `H(a || b)` without allocating an intermediate concatenation buffer.
    pub fn hash_two(self, a: &[u8], b: &[u8]) -> Vec<u8> {
        match self {
            HashAlgorithm::Sha1 => {
                let mut h = Sha1::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
            HashAlgorithm::Sha256 => {
                let mut h = Sha256::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
            HashAlgorithm::Sha384 => {
                let mut h = Sha384::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
            HashAlgorithm::Sha512 => {
                let mut h = Sha512::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
        }
    }
}

// --- SHA-1 (FIPS 180-4) ---

#[derive(Debug, Clone)]
pub struct Sha1 {
    state: [u32; 5],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    pub const fn new() -> Self {
        Self {
            state: [
                0x6745_2301,
                0xEFCD_AB89,
                0x98BA_DCFE,
                0x1032_5476,
                0xC3D2_E1F0,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn digest(data: &[u8]) -> [u8; 20] {
        let mut h = Self::new();
        h.update(data);
        h.finalize()
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) << 3);
        let mut offset = 0usize;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            offset += take;
            if self.buf_len == 64 {
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
            }
        }
        while offset + 64 <= data.len() {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[offset..offset + 64]);
            self.compress(&blk);
            offset += 64;
        }
        if offset < data.len() {
            let rem = data.len() - offset;
            self.buf[..rem].copy_from_slice(&data[offset..]);
            self.buf_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 20] {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let blk = self.buf;
            self.compress(&blk);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let blk = self.buf;
        self.compress(&blk);

        let mut out = [0u8; 20];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

// --- SHA-256 (FIPS 180-4 / RFC 6234) ---

const SHA256_K: [u32; 64] = [
    0x428A_2F98,
    0x7137_4491,
    0xB5C0_FBCF,
    0xE9B5_DBA5,
    0x3956_C25B,
    0x59F1_11F1,
    0x923F_82A4,
    0xAB1C_5ED5,
    0xD807_AA98,
    0x1283_5B01,
    0x2431_85BE,
    0x550C_7DC3,
    0x72BE_5D74,
    0x80DE_B1FE,
    0x9BDC_06A7,
    0xC19B_F174,
    0xE49B_69C1,
    0xEFBE_4786,
    0x0FC1_9DC6,
    0x240C_A1CC,
    0x2DE9_2C6F,
    0x4A74_84AA,
    0x5CB0_A9DC,
    0x76F9_88DA,
    0x983E_5152,
    0xA831_C66D,
    0xB003_27C8,
    0xBF59_7FC7,
    0xC6E0_0BF3,
    0xD5A7_9147,
    0x06CA_6351,
    0x1429_2967,
    0x27B7_0A85,
    0x2E1B_2138,
    0x4D2C_6DFC,
    0x5338_0D13,
    0x650A_7354,
    0x766A_0ABB,
    0x81C2_C92E,
    0x9272_2C85,
    0xA2BF_E8A1,
    0xA81A_664B,
    0xC24B_8B70,
    0xC76C_51A3,
    0xD192_E819,
    0xD699_0624,
    0xF40E_3585,
    0x106A_A070,
    0x19A4_C116,
    0x1E37_6C08,
    0x2748_774C,
    0x34B0_BCB5,
    0x391C_0CB3,
    0x4ED8_AA4A,
    0x5B9C_CA4F,
    0x682E_6FF3,
    0x748F_82EE,
    0x78A5_636F,
    0x84C8_7814,
    0x8CC7_0208,
    0x90BE_FFFA,
    0xA450_6CEB,
    0xBEF9_A3F7,
    0xC671_78F2,
];

/// Pure-Rust FIPS 180-4 / RFC 6234 SHA-256 streaming hasher.
#[derive(Debug, Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub const fn new() -> Self {
        Self {
            state: [
                0x6A09_E667,
                0xBB67_AE85,
                0x3C6E_F372,
                0xA54F_F53A,
                0x510E_527F,
                0x9B05_688C,
                0x1F83_D9AB,
                0x5BE0_CD19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn digest(data: &[u8]) -> [u8; 32] {
        let mut h = Self::new();
        h.update(data);
        h.finalize()
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) << 3);
        let mut offset = 0usize;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            offset += take;
            if self.buf_len == 64 {
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
            }
        }
        while offset + 64 <= data.len() {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[offset..offset + 64]);
            self.compress(&blk);
            offset += 64;
        }
        if offset < data.len() {
            let rem = data.len() - offset;
            self.buf[..rem].copy_from_slice(&data[offset..]);
            self.buf_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let blk = self.buf;
            self.compress(&blk);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let blk = self.buf;
        self.compress(&blk);

        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

// --- SHA-512 & SHA-384 (FIPS 180-4 / RFC 6234) ---

const SHA512_K: [u64; 80] = [
    0x428A_2F98_D728_AE22,
    0x7137_4491_23EF_65CD,
    0xB5C0_FBCF_EC4D_3B2F,
    0xE9B5_DBA5_8189_DBBC,
    0x3956_C25B_F348_B538,
    0x59F1_11F1_B605_D019,
    0x923F_82A4_AF19_4F9B,
    0xAB1C_5ED5_DA6D_8118,
    0xD807_AA98_A303_0242,
    0x1283_5B01_4570_6FBE,
    0x2431_85BE_4EE4_B28C,
    0x550C_7DC3_D5FF_B4E2,
    0x72BE_5D74_F27B_896F,
    0x80DE_B1FE_3B16_96B1,
    0x9BDC_06A7_25C7_1235,
    0xC19B_F174_CF69_2694,
    0xE49B_69C1_9EF1_4AD2,
    0xEFBE_4786_384F_25E3,
    0x0FC1_9DC6_8B8C_D5B5,
    0x240C_A1CC_77AC_9C65,
    0x2DE9_2C6F_592B_0275,
    0x4A74_84AA_6EA6_E483,
    0x5CB0_A9DC_BD41_FBD4,
    0x76F9_88DA_8311_53B5,
    0x983E_5152_EE66_DFAB,
    0xA831_C66D_2DB4_3210,
    0xB003_27C8_98FB_213F,
    0xBF59_7FC7_BEEF_0EE4,
    0xC6E0_0BF3_3DA8_8FC2,
    0xD5A7_9147_930A_A725,
    0x06CA_6351_E003_826F,
    0x1429_2967_0A0E_6E70,
    0x27B7_0A85_46D2_2FFC,
    0x2E1B_2138_5C26_C926,
    0x4D2C_6DFC_5AC4_2AED,
    0x5338_0D13_9D95_B3DF,
    0x650A_7354_8BAF_63DE,
    0x766A_0ABB_3C77_B2A8,
    0x81C2_C92E_47ED_AEE6,
    0x9272_2C85_1482_353B,
    0xA2BF_E8A1_4CF1_0364,
    0xA81A_664B_BC42_3001,
    0xC24B_8B70_D0F8_9791,
    0xC76C_51A3_0654_BE30,
    0xD192_E819_D6EF_5218,
    0xD699_0624_5565_A910,
    0xF40E_3585_5771_202A,
    0x106A_A070_32BB_D1B8,
    0x19A4_C116_B8D2_D0C8,
    0x1E37_6C08_5141_AB53,
    0x2748_774C_DF8E_EB99,
    0x34B0_BCB5_E19B_48A8,
    0x391C_0CB3_C5C9_5A63,
    0x4ED8_AA4A_E341_8ACB,
    0x5B9C_CA4F_7763_E373,
    0x682E_6FF3_D6B2_B8A3,
    0x748F_82EE_5DEF_B2FC,
    0x78A5_636F_4317_2F60,
    0x84C8_7814_A1F0_AB72,
    0x8CC7_0208_1A64_39EC,
    0x90BE_FFFA_2363_1E28,
    0xA450_6CEB_DE82_BDE9,
    0xBEF9_A3F7_B2C6_7915,
    0xC671_78F2_E372_532B,
    0xCA27_3ECE_EA26_619C,
    0xD186_B8C7_21C0_C207,
    0xEADA_7DD6_CDE0_EB1E,
    0xF57D_4F7F_EE6E_D178,
    0x06F0_67AA_7217_6FBA,
    0x0A63_7DC5_A2C8_98A6,
    0x113F_9804_BEF9_0DAE,
    0x1B71_0B35_131C_471B,
    0x28DB_77F5_2304_7D84,
    0x32CA_AB7B_40C7_2493,
    0x3C9E_BE0A_15C9_BEBC,
    0x431D_67C4_9C10_0D4C,
    0x4CC5_D4BE_CB3E_42B6,
    0x597F_299C_FC65_7E2A,
    0x5FCB_6FAB_3AD6_FAEC,
    0x6C44_198C_4A47_5817,
];

/// Pure-Rust FIPS 180-4 / RFC 6234 SHA-512 streaming hasher.
#[derive(Debug, Clone)]
pub struct Sha512 {
    state: [u64; 8],
    buf: [u8; 128],
    buf_len: usize,
    total_bits: u128,
}

impl Default for Sha512 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha512 {
    pub const fn new() -> Self {
        Self::with_iv([
            0x6A09_E667_F3BC_C908,
            0xBB67_AE85_84CA_A73B,
            0x3C6E_F372_FE94_F82B,
            0xA54F_F53A_5F1D_36F1,
            0x510E_527F_ADE6_82D1,
            0x9B05_688C_2B3E_6C1F,
            0x1F83_D9AB_FB41_BD6B,
            0x5BE0_CD19_137E_2179,
        ])
    }

    const fn with_iv(state: [u64; 8]) -> Self {
        Self {
            state,
            buf: [0u8; 128],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn digest(data: &[u8]) -> [u8; 64] {
        let mut h = Self::new();
        h.update(data);
        h.finalize()
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u128) << 3);
        let mut offset = 0usize;
        if self.buf_len > 0 {
            let take = (128 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            offset += take;
            if self.buf_len == 128 {
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
            }
        }
        while offset + 128 <= data.len() {
            let mut blk = [0u8; 128];
            blk.copy_from_slice(&data[offset..offset + 128]);
            self.compress(&blk);
            offset += 128;
        }
        if offset < data.len() {
            let rem = data.len() - offset;
            self.buf[..rem].copy_from_slice(&data[offset..]);
            self.buf_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 64] {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 112 {
            for b in &mut self.buf[self.buf_len..128] {
                *b = 0;
            }
            let blk = self.buf;
            self.compress(&blk);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..112] {
            *b = 0;
        }
        self.buf[112..128].copy_from_slice(&self.total_bits.to_be_bytes());
        let blk = self.buf;
        self.compress(&blk);

        let mut out = [0u8; 64];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 128]) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes([
                block[i * 8],
                block[i * 8 + 1],
                block[i * 8 + 2],
                block[i * 8 + 3],
                block[i * 8 + 4],
                block[i * 8 + 5],
                block[i * 8 + 6],
                block[i * 8 + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA512_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

/// Pure-Rust FIPS 180-4 SHA-384 streaming hasher (reuses SHA-512 compression with SHA-384 IV).
#[derive(Debug, Clone)]
pub struct Sha384 {
    inner: Sha512,
}

impl Default for Sha384 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha384 {
    pub const fn new() -> Self {
        Self {
            inner: Sha512::with_iv([
                0xCBBB_9D5D_C105_9ED8,
                0x629A_292A_367C_D507,
                0x9159_015A_3070_DD17,
                0x152F_ECD8_F70E_5939,
                0x6733_2667_FFC0_0B31,
                0x8EB4_4A87_6858_1511,
                0xDB0C_2E0D_64F9_8FA7,
                0x47B5_481D_BEFA_4FA4,
            ]),
        }
    }

    pub fn digest(data: &[u8]) -> [u8; 48] {
        let mut h = Self::new();
        h.update(data);
        h.finalize()
    }

    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    pub fn finalize(self) -> [u8; 48] {
        let full = self.inner.finalize();
        let mut out = [0u8; 48];
        out.copy_from_slice(&full[..48]);
        out
    }
}

// ---------------------------------------------------------------------------
// RFC 2104 HMAC (HMAC-SHA256, HMAC-SHA512, and generic HashAlgorithm HMAC)
// ---------------------------------------------------------------------------

/// Streaming RFC 2104 HMAC-SHA256.
#[derive(Debug, Clone)]
pub struct HmacSha256 {
    inner: Sha256,
    outer_key_pad: [u8; 64],
}

impl HmacSha256 {
    pub fn new(key: &[u8]) -> Self {
        let mut key_block = [0u8; 64];
        if key.len() > 64 {
            let h = Sha256::digest(key);
            key_block[..32].copy_from_slice(&h);
        } else {
            key_block[..key.len()].copy_from_slice(key);
        }
        let mut inner_pad = [0x36u8; 64];
        let mut outer_pad = [0x5Cu8; 64];
        for i in 0..64 {
            inner_pad[i] ^= key_block[i];
            outer_pad[i] ^= key_block[i];
        }
        zeroize_bytes(&mut key_block);
        let mut inner = Sha256::new();
        inner.update(&inner_pad);
        zeroize_bytes(&mut inner_pad);
        Self {
            inner,
            outer_key_pad: outer_pad,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let inner_hash = self.inner.finalize();
        let mut outer = Sha256::new();
        outer.update(&self.outer_key_pad);
        outer.update(&inner_hash);
        zeroize_bytes(&mut self.outer_key_pad);
        outer.finalize()
    }

    pub fn mac(key: &[u8], data: &[u8]) -> [u8; 32] {
        let mut h = Self::new(key);
        h.update(data);
        h.finalize()
    }

    pub fn verify_ct(key: &[u8], data: &[u8], expected: &[u8]) -> bool {
        let computed = Self::mac(key, data);
        ct_eq(&computed, expected)
    }
}

/// Streaming RFC 2104 HMAC-SHA512.
#[derive(Debug, Clone)]
pub struct HmacSha512 {
    inner: Sha512,
    outer_key_pad: [u8; 128],
}

impl HmacSha512 {
    pub fn new(key: &[u8]) -> Self {
        let mut key_block = [0u8; 128];
        if key.len() > 128 {
            let h = Sha512::digest(key);
            key_block[..64].copy_from_slice(&h);
        } else {
            key_block[..key.len()].copy_from_slice(key);
        }
        let mut inner_pad = [0x36u8; 128];
        let mut outer_pad = [0x5Cu8; 128];
        for i in 0..128 {
            inner_pad[i] ^= key_block[i];
            outer_pad[i] ^= key_block[i];
        }
        zeroize_bytes(&mut key_block);
        let mut inner = Sha512::new();
        inner.update(&inner_pad);
        zeroize_bytes(&mut inner_pad);
        Self {
            inner,
            outer_key_pad: outer_pad,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    pub fn finalize(mut self) -> [u8; 64] {
        let inner_hash = self.inner.finalize();
        let mut outer = Sha512::new();
        outer.update(&self.outer_key_pad);
        outer.update(&inner_hash);
        zeroize_bytes(&mut self.outer_key_pad);
        outer.finalize()
    }

    pub fn mac(key: &[u8], data: &[u8]) -> [u8; 64] {
        let mut h = Self::new(key);
        h.update(data);
        h.finalize()
    }

    pub fn verify_ct(key: &[u8], data: &[u8], expected: &[u8]) -> bool {
        let computed = Self::mac(key, data);
        ct_eq(&computed, expected)
    }
}

/// Generic RFC 2104 HMAC for any supported `HashAlgorithm`.
pub fn hmac_compute(alg: HashAlgorithm, key: &[u8], data: &[u8]) -> Vec<u8> {
    match alg {
        HashAlgorithm::Sha256 => HmacSha256::mac(key, data).to_vec(),
        HashAlgorithm::Sha512 => HmacSha512::mac(key, data).to_vec(),
        HashAlgorithm::Sha1 | HashAlgorithm::Sha384 => {
            let block_len = alg.block_len();
            let mut key_block = vec![0u8; block_len];
            if key.len() > block_len {
                let h = alg.hash(key);
                key_block[..h.len()].copy_from_slice(&h);
            } else {
                key_block[..key.len()].copy_from_slice(key);
            }
            let mut inner_pad = vec![0x36u8; block_len];
            let mut outer_pad = vec![0x5Cu8; block_len];
            for i in 0..block_len {
                inner_pad[i] ^= key_block[i];
                outer_pad[i] ^= key_block[i];
            }
            zeroize_bytes(&mut key_block);
            let inner_hash = alg.hash_two(&inner_pad, data);
            let mac = alg.hash_two(&outer_pad, &inner_hash);
            zeroize_bytes(&mut inner_pad);
            zeroize_bytes(&mut outer_pad);
            mac
        }
    }
}

// ---------------------------------------------------------------------------
// FIPS-197 AES-128 / AES-192 / AES-256 Block Cipher + CBC Mode + PKCS#7 Padding
// ---------------------------------------------------------------------------

const AES_SBOX: [u8; 256] = [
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

const AES_INV_SBOX: [u8; 256] = [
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

const AES_RCON: [u8; 11] = [
    0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1B, 0x36,
];

/// Multiplication by `x` (`0x02`) in GF(2^8) modulo `x^8 + x^4 + x^3 + x + 1` (`0x11B`).
#[inline]
const fn gf_xtime(x: u8) -> u8 {
    let hi = (x >> 7) & 1;
    (x << 1) ^ (hi.wrapping_neg() & 0x1B)
}

#[inline]
const fn gf_mul2(x: u8) -> u8 {
    gf_xtime(x)
}

#[inline]
const fn gf_mul3(x: u8) -> u8 {
    gf_xtime(x) ^ x
}

#[inline]
const fn gf_mul4(x: u8) -> u8 {
    gf_xtime(gf_xtime(x))
}

#[inline]
const fn gf_mul8(x: u8) -> u8 {
    gf_xtime(gf_mul4(x))
}

#[inline]
const fn gf_mul9(x: u8) -> u8 {
    gf_mul8(x) ^ x
}

#[inline]
const fn gf_mul11(x: u8) -> u8 {
    gf_mul8(x) ^ gf_mul2(x) ^ x
}

#[inline]
const fn gf_mul13(x: u8) -> u8 {
    gf_mul8(x) ^ gf_mul4(x) ^ x
}

#[inline]
const fn gf_mul14(x: u8) -> u8 {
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

        for r in 1..self.rounds {
            sub_bytes(&mut s);
            shift_rows(&mut s);
            mix_columns(&mut s);
            add_round_key(&mut s, &self.round_keys[r]);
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

        for r in (1..self.rounds).rev() {
            inv_shift_rows(&mut s);
            inv_sub_bytes(&mut s);
            add_round_key(&mut s, &self.round_keys[r]);
            inv_mix_columns(&mut s);
        }

        inv_shift_rows(&mut s);
        inv_sub_bytes(&mut s);
        add_round_key(&mut s, &self.round_keys[0]);
        s
    }
}

#[inline]
fn add_round_key(state: &mut [u8; 16], rk: &[u8; 16]) {
    for i in 0..16 {
        state[i] ^= rk[i];
    }
}

#[inline]
fn sub_bytes(state: &mut [u8; 16]) {
    for b in state.iter_mut() {
        *b = AES_SBOX[*b as usize];
    }
}

#[inline]
fn inv_sub_bytes(state: &mut [u8; 16]) {
    for b in state.iter_mut() {
        *b = AES_INV_SBOX[*b as usize];
    }
}

#[inline]
fn shift_rows(s: &mut [u8; 16]) {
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
fn inv_shift_rows(s: &mut [u8; 16]) {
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
fn mix_columns(s: &mut [u8; 16]) {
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
fn inv_mix_columns(s: &mut [u8; 16]) {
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
fn zero_pad_to_block(data: &[u8], block_size: usize) -> Vec<u8> {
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

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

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

// ---------------------------------------------------------------------------
// MS-OFFCRYPTO Agile EncryptionInfo Model, Parser & Canonical Builder
// ---------------------------------------------------------------------------

/// Supported Agile cipher algorithms (AES only; RC2/DES rejected Fail-Closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgileCipherAlgorithm {
    Aes,
}

impl AgileCipherAlgorithm {
    pub fn from_xml_name(name: &str) -> Result<Self, CryptoError> {
        match name.trim() {
            "AES" => Ok(AgileCipherAlgorithm::Aes),
            _ => Err(CryptoError::UnsupportedAlgorithm(
                "only AES cipherAlgorithm is supported",
            )),
        }
    }

    pub const fn xml_name(self) -> &'static str {
        match self {
            AgileCipherAlgorithm::Aes => "AES",
        }
    }
}

/// Supported Agile chaining modes (CBC per MS-OFFCRYPTO standard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgileChainingMode {
    ChainingModeCbc,
}

impl AgileChainingMode {
    pub fn from_xml_name(name: &str) -> Result<Self, CryptoError> {
        match name.trim() {
            "ChainingModeCBC" => Ok(AgileChainingMode::ChainingModeCbc),
            _ => Err(CryptoError::UnsupportedAlgorithm(
                "only ChainingModeCBC is supported",
            )),
        }
    }

    pub const fn xml_name(self) -> &'static str {
        match self {
            AgileChainingMode::ChainingModeCbc => "ChainingModeCBC",
        }
    }
}

/// `<keyData .../>` descriptor governing `EncryptedPackage` stream encryption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgileKeyData {
    pub salt_size: usize,
    pub block_size: usize,
    pub key_bits: usize,
    pub hash_size: usize,
    pub cipher_algorithm: AgileCipherAlgorithm,
    pub cipher_chaining: AgileChainingMode,
    pub hash_algorithm: HashAlgorithm,
    pub salt_value: Vec<u8>,
}

/// `<dataIntegrity .../>` HMAC descriptor over the `EncryptedPackage` stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgileDataIntegrity {
    pub encrypted_hmac_key: Vec<u8>,
    pub encrypted_hmac_value: Vec<u8>,
}

/// `<p:encryptedKey .../>` password key encryptor descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgilePasswordKeyEncryptor {
    pub spin_count: u32,
    pub salt_size: usize,
    pub block_size: usize,
    pub key_bits: usize,
    pub hash_size: usize,
    pub cipher_algorithm: AgileCipherAlgorithm,
    pub cipher_chaining: AgileChainingMode,
    pub hash_algorithm: HashAlgorithm,
    pub salt_value: Vec<u8>,
    pub encrypted_verifier_hash_input: Vec<u8>,
    pub encrypted_verifier_hash_value: Vec<u8>,
    pub encrypted_key_value: Vec<u8>,
}

/// Complete parsed `EncryptionInfo` Agile descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgileEncryptionInfo {
    pub key_data: AgileKeyData,
    pub data_integrity: Option<AgileDataIntegrity>,
    pub password_encryptor: AgilePasswordKeyEncryptor,
}

/// Encryption profile selector when creating a new Agile-encrypted OOXML package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgileEncryptionProfile {
    pub key_bits: usize,
    pub hash_algorithm: HashAlgorithm,
    pub spin_count: u32,
}

impl AgileEncryptionProfile {
    /// Modern Office default: AES-256-CBC + SHA-512 + 100,000 KDF spins.
    pub const AES256_SHA512: Self = Self {
        key_bits: 256,
        hash_algorithm: HashAlgorithm::Sha512,
        spin_count: 100_000,
    };

    /// Standard Office 2010/2013 profile: AES-128-CBC + SHA-256 + 100,000 KDF spins.
    pub const AES128_SHA256: Self = Self {
        key_bits: 128,
        hash_algorithm: HashAlgorithm::Sha256,
        spin_count: 100_000,
    };
}

impl Default for AgileEncryptionProfile {
    fn default() -> Self {
        Self::AES256_SHA512
    }
}

/// Parses a binary `EncryptionInfo` stream (8-byte version/flags header + UTF-8 Agile XML)
/// with Fail-Closed DTD/XXE/depth/spinCount/algorithm validation.
pub fn parse_agile_encryption_info(
    raw_stream: &[u8],
    limits: AgileCryptoLimits,
) -> Result<AgileEncryptionInfo, CryptoError> {
    if raw_stream.len() < 8 {
        return Err(CryptoError::InvalidEncryptionInfoHeader(
            "stream shorter than 8-byte header",
        ));
    }
    let major = u16::from_le_bytes([raw_stream[0], raw_stream[1]]);
    let minor = u16::from_le_bytes([raw_stream[2], raw_stream[3]]);
    let flags = u32::from_le_bytes([raw_stream[4], raw_stream[5], raw_stream[6], raw_stream[7]]);

    if major != AGILE_VERSION_MAJOR || minor != AGILE_VERSION_MINOR {
        return Err(CryptoError::InvalidEncryptionInfoHeader(
            "expected Agile version 4.4",
        ));
    }
    if (flags & AGILE_FLAGS) == 0 {
        return Err(CryptoError::InvalidEncryptionInfoHeader(
            "missing Agile flag 0x40",
        ));
    }

    let xml_bytes = &raw_stream[8..];
    if xml_bytes.len() > limits.max_info_xml_bytes {
        return Err(CryptoError::SecurityLimitExceeded(
            "EncryptionInfo XML exceeds max_info_xml_bytes",
        ));
    }
    let trimmed_bytes = match xml_bytes.iter().rposition(|&b| b != 0) {
        Some(end) => &xml_bytes[..=end],
        None => return Err(CryptoError::MalformedEncryptionInfoXml("empty XML body")),
    };
    let xml = std::str::from_utf8(trimmed_bytes)
        .map_err(|_| CryptoError::MalformedEncryptionInfoXml("invalid UTF-8"))?;
    parse_agile_encryption_info_xml(xml, limits)
}

/// Parses the XML body of an Agile `EncryptionInfo` stream.
pub fn parse_agile_encryption_info_xml(
    xml: &str,
    limits: AgileCryptoLimits,
) -> Result<AgileEncryptionInfo, CryptoError> {
    let mut reader = XmlTokenReader::with_max_depth(xml, limits.max_xml_depth)
        .map_err(|_| CryptoError::MalformedEncryptionInfoXml("DTD/entity or depth violation"))?;

    let mut key_data: Option<AgileKeyData> = None;
    let mut data_integrity: Option<AgileDataIntegrity> = None;
    let mut password_encryptor: Option<AgilePasswordKeyEncryptor> = None;

    loop {
        let ev = reader
            .next_event()
            .map_err(|_| CryptoError::MalformedEncryptionInfoXml("XML syntax error"))?;
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::StartElement {
                local_name,
                attrs_raw,
                ..
            } => match local_name {
                "keyData" => {
                    key_data = Some(parse_key_data_attrs(attrs_raw)?);
                }
                "dataIntegrity" => {
                    data_integrity = Some(parse_data_integrity_attrs(attrs_raw)?);
                }
                "encryptedKey" => {
                    password_encryptor = Some(parse_password_encryptor_attrs(attrs_raw, limits)?);
                }
                _ => {}
            },
            _ => {}
        }
    }

    let kd = key_data.ok_or(CryptoError::MalformedEncryptionInfoXml("missing <keyData>"))?;
    let pe = password_encryptor.ok_or(CryptoError::MalformedEncryptionInfoXml(
        "missing password <encryptedKey>",
    ))?;

    Ok(AgileEncryptionInfo {
        key_data: kd,
        data_integrity,
        password_encryptor: pe,
    })
}

fn find_attr_value<'a>(attrs_raw: &'a str, target: &str) -> Option<&'a str> {
    for (_raw_k, local_k, val) in iter_xml_attrs(attrs_raw) {
        if local_k == target {
            return Some(val);
        }
    }
    None
}

fn parse_usize_attr(attrs_raw: &str, name: &'static str) -> Result<usize, CryptoError> {
    let raw = find_attr_value(attrs_raw, name).ok_or(CryptoError::MalformedEncryptionInfoXml(
        "missing numeric attribute",
    ))?;
    raw.trim()
        .parse::<usize>()
        .map_err(|_| CryptoError::MalformedEncryptionInfoXml("invalid numeric attribute"))
}

fn parse_key_data_attrs(attrs_raw: &str) -> Result<AgileKeyData, CryptoError> {
    let salt_size = parse_usize_attr(attrs_raw, "saltSize")?;
    let block_size = parse_usize_attr(attrs_raw, "blockSize")?;
    let key_bits = parse_usize_attr(attrs_raw, "keyBits")?;
    let hash_size = parse_usize_attr(attrs_raw, "hashSize")?;

    let cipher_algorithm =
        AgileCipherAlgorithm::from_xml_name(find_attr_value(attrs_raw, "cipherAlgorithm").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing cipherAlgorithm"),
        )?)?;
    let cipher_chaining =
        AgileChainingMode::from_xml_name(find_attr_value(attrs_raw, "cipherChaining").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing cipherChaining"),
        )?)?;
    let hash_algorithm =
        HashAlgorithm::from_xml_name(find_attr_value(attrs_raw, "hashAlgorithm").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing hashAlgorithm"),
        )?)?;
    let salt_value = base64_decode(
        find_attr_value(attrs_raw, "saltValue")
            .ok_or(CryptoError::MalformedEncryptionInfoXml("missing saltValue"))?,
    )?;

    validate_cipher_params(
        salt_size,
        block_size,
        key_bits,
        hash_size,
        hash_algorithm,
        &salt_value,
    )?;

    Ok(AgileKeyData {
        salt_size,
        block_size,
        key_bits,
        hash_size,
        cipher_algorithm,
        cipher_chaining,
        hash_algorithm,
        salt_value,
    })
}

fn parse_data_integrity_attrs(attrs_raw: &str) -> Result<AgileDataIntegrity, CryptoError> {
    let encrypted_hmac_key = base64_decode(find_attr_value(attrs_raw, "encryptedHmacKey").ok_or(
        CryptoError::MalformedEncryptionInfoXml("missing encryptedHmacKey"),
    )?)?;
    let encrypted_hmac_value =
        base64_decode(find_attr_value(attrs_raw, "encryptedHmacValue").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing encryptedHmacValue"),
        )?)?;
    if encrypted_hmac_key.is_empty()
        || encrypted_hmac_key.len() % 16 != 0
        || encrypted_hmac_value.is_empty()
        || encrypted_hmac_value.len() % 16 != 0
    {
        return Err(CryptoError::MalformedEncryptionInfoXml(
            "dataIntegrity ciphertext not block-aligned",
        ));
    }
    Ok(AgileDataIntegrity {
        encrypted_hmac_key,
        encrypted_hmac_value,
    })
}

fn parse_password_encryptor_attrs(
    attrs_raw: &str,
    limits: AgileCryptoLimits,
) -> Result<AgilePasswordKeyEncryptor, CryptoError> {
    let spin_count_u64 = find_attr_value(attrs_raw, "spinCount")
        .ok_or(CryptoError::MalformedEncryptionInfoXml("missing spinCount"))?
        .trim()
        .parse::<u64>()
        .map_err(|_| CryptoError::MalformedEncryptionInfoXml("invalid spinCount"))?;
    if spin_count_u64 > limits.max_spin_count as u64 {
        return Err(CryptoError::SecurityLimitExceeded(
            "spinCount exceeds max_spin_count limit",
        ));
    }
    let spin_count = spin_count_u64 as u32;

    let salt_size = parse_usize_attr(attrs_raw, "saltSize")?;
    let block_size = parse_usize_attr(attrs_raw, "blockSize")?;
    let key_bits = parse_usize_attr(attrs_raw, "keyBits")?;
    let hash_size = parse_usize_attr(attrs_raw, "hashSize")?;

    let cipher_algorithm =
        AgileCipherAlgorithm::from_xml_name(find_attr_value(attrs_raw, "cipherAlgorithm").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing cipherAlgorithm"),
        )?)?;
    let cipher_chaining =
        AgileChainingMode::from_xml_name(find_attr_value(attrs_raw, "cipherChaining").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing cipherChaining"),
        )?)?;
    let hash_algorithm =
        HashAlgorithm::from_xml_name(find_attr_value(attrs_raw, "hashAlgorithm").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing hashAlgorithm"),
        )?)?;
    let salt_value = base64_decode(
        find_attr_value(attrs_raw, "saltValue")
            .ok_or(CryptoError::MalformedEncryptionInfoXml("missing saltValue"))?,
    )?;
    let encrypted_verifier_hash_input = base64_decode(
        find_attr_value(attrs_raw, "encryptedVerifierHashInput").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing encryptedVerifierHashInput"),
        )?,
    )?;
    let encrypted_verifier_hash_value = base64_decode(
        find_attr_value(attrs_raw, "encryptedVerifierHashValue").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing encryptedVerifierHashValue"),
        )?,
    )?;
    let encrypted_key_value =
        base64_decode(find_attr_value(attrs_raw, "encryptedKeyValue").ok_or(
            CryptoError::MalformedEncryptionInfoXml("missing encryptedKeyValue"),
        )?)?;

    validate_cipher_params(
        salt_size,
        block_size,
        key_bits,
        hash_size,
        hash_algorithm,
        &salt_value,
    )?;

    if encrypted_verifier_hash_input.is_empty()
        || encrypted_verifier_hash_input.len() % block_size != 0
        || encrypted_verifier_hash_value.is_empty()
        || encrypted_verifier_hash_value.len() % block_size != 0
        || encrypted_key_value.is_empty()
        || encrypted_key_value.len() % block_size != 0
    {
        return Err(CryptoError::MalformedEncryptionInfoXml(
            "password encryptor ciphertexts must be block-aligned",
        ));
    }

    Ok(AgilePasswordKeyEncryptor {
        spin_count,
        salt_size,
        block_size,
        key_bits,
        hash_size,
        cipher_algorithm,
        cipher_chaining,
        hash_algorithm,
        salt_value,
        encrypted_verifier_hash_input,
        encrypted_verifier_hash_value,
        encrypted_key_value,
    })
}

fn validate_cipher_params(
    salt_size: usize,
    block_size: usize,
    key_bits: usize,
    hash_size: usize,
    hash_alg: HashAlgorithm,
    salt: &[u8],
) -> Result<(), CryptoError> {
    if block_size != 16 {
        return Err(CryptoError::UnsupportedAlgorithm(
            "AES blockSize must be 16",
        ));
    }
    if !matches!(key_bits, 128 | 192 | 256) {
        return Err(CryptoError::UnsupportedAlgorithm(
            "AES keyBits must be 128, 192, or 256",
        ));
    }
    if hash_size != hash_alg.digest_len() {
        return Err(CryptoError::MalformedEncryptionInfoXml(
            "hashSize does not match hashAlgorithm digest length",
        ));
    }
    if salt_size == 0 || salt_size > 64 || salt.len() != salt_size {
        return Err(CryptoError::MalformedEncryptionInfoXml(
            "saltValue length does not match saltSize",
        ));
    }
    Ok(())
}

/// Serializes an `AgileEncryptionInfo` into canonical ECMA-376 / MS-OFFCRYPTO XML.
pub fn build_agile_encryption_info_xml(info: &AgileEncryptionInfo) -> String {
    let kd = &info.key_data;
    let pe = &info.password_encryptor;
    let mut xml = String::with_capacity(1024);
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" \
xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">",
    );
    xml.push_str(&format!(
        "<keyData saltSize=\"{}\" blockSize=\"{}\" keyBits=\"{}\" hashSize=\"{}\" \
cipherAlgorithm=\"{}\" cipherChaining=\"{}\" hashAlgorithm=\"{}\" saltValue=\"{}\"/>",
        kd.salt_size,
        kd.block_size,
        kd.key_bits,
        kd.hash_size,
        kd.cipher_algorithm.xml_name(),
        kd.cipher_chaining.xml_name(),
        kd.hash_algorithm.xml_name(),
        base64_encode(&kd.salt_value),
    ));
    if let Some(di) = &info.data_integrity {
        xml.push_str(&format!(
            "<dataIntegrity encryptedHmacKey=\"{}\" encryptedHmacValue=\"{}\"/>",
            base64_encode(&di.encrypted_hmac_key),
            base64_encode(&di.encrypted_hmac_value),
        ));
    }
    xml.push_str(
        "<keyEncryptors>\
<keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">",
    );
    xml.push_str(&format!(
        "<p:encryptedKey spinCount=\"{}\" saltSize=\"{}\" blockSize=\"{}\" keyBits=\"{}\" \
hashSize=\"{}\" cipherAlgorithm=\"{}\" cipherChaining=\"{}\" hashAlgorithm=\"{}\" \
saltValue=\"{}\" encryptedVerifierHashInput=\"{}\" encryptedVerifierHashValue=\"{}\" \
encryptedKeyValue=\"{}\"/>",
        pe.spin_count,
        pe.salt_size,
        pe.block_size,
        pe.key_bits,
        pe.hash_size,
        pe.cipher_algorithm.xml_name(),
        pe.cipher_chaining.xml_name(),
        pe.hash_algorithm.xml_name(),
        base64_encode(&pe.salt_value),
        base64_encode(&pe.encrypted_verifier_hash_input),
        base64_encode(&pe.encrypted_verifier_hash_value),
        base64_encode(&pe.encrypted_key_value),
    ));
    xml.push_str("</keyEncryptor></keyEncryptors></encryption>");
    xml
}

/// Serializes the full binary `EncryptionInfo` stream (8-byte Agile 4.4 header + XML bytes).
pub fn build_agile_encryption_info_stream(info: &AgileEncryptionInfo) -> Vec<u8> {
    let xml = build_agile_encryption_info_xml(info);
    let mut out = Vec::with_capacity(8 + xml.len());
    out.extend_from_slice(&AGILE_VERSION_MAJOR.to_le_bytes());
    out.extend_from_slice(&AGILE_VERSION_MINOR.to_le_bytes());
    out.extend_from_slice(&AGILE_FLAGS.to_le_bytes());
    out.extend_from_slice(xml.as_bytes());
    out
}

// ---------------------------------------------------------------------------
// MS-OFFCRYPTO Agile KDF, Verifier, Key Wrap/Unwrap, Package Segments & HMAC
// ---------------------------------------------------------------------------

/// Truncates or right-pads `input` with `0x36` bytes to exactly `target_len` (MS-OFFCRYPTO 2.3.4.11).
pub fn truncate_or_pad_0x36(input: &[u8], target_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_len);
    if input.len() >= target_len {
        out.extend_from_slice(&input[..target_len]);
    } else {
        out.extend_from_slice(input);
        out.resize(target_len, 0x36);
    }
    out
}

/// Encodes a password string into UTF-16LE bytes per MS-OFFCRYPTO Section 2.3.4.11.
pub fn password_to_utf16le(password: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(password.len() * 2);
    for unit in password.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Computes the MS-OFFCRYPTO Agile spun password hash:
/// - `H_0 = H(salt || UTF16LE(password))`
/// - `H_{n+1} = H(n.to_le_bytes() || H_n)` for `n = 0..spin_count`
pub fn derive_agile_spun_hash(
    hash_alg: HashAlgorithm,
    salt: &[u8],
    password: &str,
    spin_count: u32,
) -> Vec<u8> {
    let mut pw_utf16 = password_to_utf16le(password);
    let mut h = hash_alg.hash_two(salt, &pw_utf16);
    zeroize_bytes(&mut pw_utf16);

    for iter in 0..spin_count {
        let iter_le = iter.to_le_bytes();
        h = hash_alg.hash_two(&iter_le, &h);
    }
    h
}

/// Derives a block-key-specific encryption key (`key_bits / 8` bytes) from the spun hash `H_spin`.
pub fn derive_agile_block_key(
    hash_alg: HashAlgorithm,
    spun_hash: &[u8],
    block_key: &[u8],
    key_bits: usize,
) -> Vec<u8> {
    let h_final = hash_alg.hash_two(spun_hash, block_key);
    truncate_or_pad_0x36(&h_final, key_bits / 8)
}

/// Generates a 16-byte AES IV per MS-OFFCRYPTO Section 2.3.4.12:
/// - If `block_key` is `Some(bk)`: `truncate_or_pad_0x36(H(salt || bk), 16)`
/// - If `block_key` is `None`: `truncate_or_pad_0x36(salt, 16)`
pub fn generate_agile_iv(
    hash_alg: HashAlgorithm,
    salt: &[u8],
    block_key: Option<&[u8]>,
) -> [u8; 16] {
    let raw = match block_key {
        Some(bk) => {
            let h = hash_alg.hash_two(salt, bk);
            truncate_or_pad_0x36(&h, 16)
        }
        None => truncate_or_pad_0x36(salt, 16),
    };
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&raw[..16]);
    iv
}

/// Verifies `password` against `AgilePasswordKeyEncryptor` and unwraps the document's
/// master `secret_key` (`key_data.key_bits / 8` bytes).
pub fn verify_password_and_unwrap_key(
    info: &AgileEncryptionInfo,
    password: &str,
) -> Result<Vec<u8>, CryptoError> {
    let pe = &info.password_encryptor;
    let mut spun =
        derive_agile_spun_hash(pe.hash_algorithm, &pe.salt_value, password, pe.spin_count);
    let iv = generate_agile_iv(pe.hash_algorithm, &pe.salt_value, None);

    // 1. Decrypt verifierHashInput
    let mut k_input = derive_agile_block_key(
        pe.hash_algorithm,
        &spun,
        &BLOCK_KEY_VERIFIER_HASH_INPUT,
        pe.key_bits,
    );
    let aes_input = AesKey::new(&k_input)?;
    zeroize_bytes(&mut k_input);
    let mut dec_input = aes_cbc_decrypt_blocks(&aes_input, &iv, &pe.encrypted_verifier_hash_input)?;
    if dec_input.len() < pe.salt_size {
        zeroize_bytes(&mut spun);
        zeroize_bytes(&mut dec_input);
        return Err(CryptoError::WrongPassword);
    }
    let computed_verifier_hash = pe.hash_algorithm.hash(&dec_input[..pe.salt_size]);
    zeroize_bytes(&mut dec_input);

    // 2. Decrypt verifierHashValue and compare in constant time
    let mut k_val = derive_agile_block_key(
        pe.hash_algorithm,
        &spun,
        &BLOCK_KEY_VERIFIER_HASH_VALUE,
        pe.key_bits,
    );
    let aes_val = AesKey::new(&k_val)?;
    zeroize_bytes(&mut k_val);
    let mut dec_val = aes_cbc_decrypt_blocks(&aes_val, &iv, &pe.encrypted_verifier_hash_value)?;
    if dec_val.len() < pe.hash_size {
        zeroize_bytes(&mut spun);
        zeroize_bytes(&mut dec_val);
        return Err(CryptoError::WrongPassword);
    }
    let ok = ct_eq(&computed_verifier_hash, &dec_val[..pe.hash_size]);
    zeroize_bytes(&mut dec_val);
    if !ok {
        zeroize_bytes(&mut spun);
        return Err(CryptoError::WrongPassword);
    }

    // 3. Unwrap master secret_key from encryptedKeyValue
    let mut k_wrap = derive_agile_block_key(
        pe.hash_algorithm,
        &spun,
        &BLOCK_KEY_ENCRYPTED_KEY_VALUE,
        pe.key_bits,
    );
    zeroize_bytes(&mut spun);
    let aes_wrap = AesKey::new(&k_wrap)?;
    zeroize_bytes(&mut k_wrap);

    let mut unwrapped = aes_cbc_decrypt_blocks(&aes_wrap, &iv, &pe.encrypted_key_value)?;
    let secret_key_len = info.key_data.key_bits / 8;
    if unwrapped.len() < secret_key_len {
        zeroize_bytes(&mut unwrapped);
        return Err(CryptoError::InvalidKeyLength(unwrapped.len()));
    }
    unwrapped.truncate(secret_key_len);
    Ok(unwrapped)
}

/// Verifies `dataIntegrity` HMAC over the raw `EncryptedPackage` stream (including its 8-byte size header).
pub fn verify_agile_data_integrity(
    info: &AgileEncryptionInfo,
    secret_key: &[u8],
    encrypted_package: &[u8],
) -> Result<(), CryptoError> {
    let Some(di) = &info.data_integrity else {
        return Ok(());
    };
    let kd = &info.key_data;
    let aes = AesKey::new(secret_key)?;

    let iv_key = generate_agile_iv(kd.hash_algorithm, &kd.salt_value, Some(&BLOCK_KEY_HMAC_KEY));
    let mut hmac_key_padded = aes_cbc_decrypt_blocks(&aes, &iv_key, &di.encrypted_hmac_key)?;
    if hmac_key_padded.len() < kd.hash_size {
        zeroize_bytes(&mut hmac_key_padded);
        return Err(CryptoError::IntegrityCheckFailed);
    }
    let hmac_key = &hmac_key_padded[..kd.hash_size];

    let iv_val = generate_agile_iv(
        kd.hash_algorithm,
        &kd.salt_value,
        Some(&BLOCK_KEY_HMAC_VALUE),
    );
    let mut expected_hmac_padded = aes_cbc_decrypt_blocks(&aes, &iv_val, &di.encrypted_hmac_value)?;
    if expected_hmac_padded.len() < kd.hash_size {
        zeroize_bytes(&mut hmac_key_padded);
        zeroize_bytes(&mut expected_hmac_padded);
        return Err(CryptoError::IntegrityCheckFailed);
    }

    let computed = hmac_compute(kd.hash_algorithm, hmac_key, encrypted_package);
    let ok = ct_eq(&computed, &expected_hmac_padded[..kd.hash_size]);
    zeroize_bytes(&mut hmac_key_padded);
    zeroize_bytes(&mut expected_hmac_padded);

    if ok {
        Ok(())
    } else {
        Err(CryptoError::IntegrityCheckFailed)
    }
}

/// Encrypts a plaintext OOXML ZIP package into a 4096-byte-segmented `EncryptedPackage` stream
/// prefixed with its 8-byte little-endian uncompressed size.
pub fn encrypt_agile_package_stream(
    key_data: &AgileKeyData,
    secret_key: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let aes = AesKey::new(secret_key)?;
    let total_len = plaintext.len() as u64;
    let padded_total = if plaintext.is_empty() {
        0
    } else {
        plaintext.len().div_ceil(16) * 16
    };
    let mut out = Vec::with_capacity(8 + padded_total);
    out.extend_from_slice(&total_len.to_le_bytes());

    for (seg_idx, chunk) in plaintext.chunks(ENCRYPTED_PACKAGE_SEGMENT_SIZE).enumerate() {
        let seg_le = (seg_idx as u32).to_le_bytes();
        let iv = generate_agile_iv(key_data.hash_algorithm, &key_data.salt_value, Some(&seg_le));
        let padded = zero_pad_to_block(chunk, key_data.block_size);
        let ct = aes_cbc_encrypt_blocks(&aes, &iv, &padded)?;
        out.extend_from_slice(&ct);
    }
    Ok(out)
}

/// Decrypts a 4096-byte-segmented `EncryptedPackage` stream using `key_data` and `secret_key`,
/// validating the 8-byte plaintext length header against `limits.max_plaintext_bytes`.
pub fn decrypt_agile_package_stream(
    key_data: &AgileKeyData,
    secret_key: &[u8],
    encrypted_package: &[u8],
    limits: AgileCryptoLimits,
) -> Result<Vec<u8>, CryptoError> {
    if encrypted_package.len() < 8 {
        return Err(CryptoError::TruncatedEncryptedPackage);
    }
    let declared_len = u64::from_le_bytes([
        encrypted_package[0],
        encrypted_package[1],
        encrypted_package[2],
        encrypted_package[3],
        encrypted_package[4],
        encrypted_package[5],
        encrypted_package[6],
        encrypted_package[7],
    ]);
    if declared_len > limits.max_plaintext_bytes as u64 {
        return Err(CryptoError::SecurityLimitExceeded(
            "EncryptedPackage plaintext size exceeds max_plaintext_bytes",
        ));
    }
    let target_len = declared_len as usize;
    let body = &encrypted_package[8..];
    if body.len() % key_data.block_size != 0 {
        return Err(CryptoError::InvalidBlockLength(body.len()));
    }
    if body.len() < target_len {
        return Err(CryptoError::TruncatedEncryptedPackage);
    }

    let aes = AesKey::new(secret_key)?;
    let mut plain = Vec::with_capacity(target_len);
    for (seg_idx, chunk) in body.chunks(ENCRYPTED_PACKAGE_SEGMENT_SIZE).enumerate() {
        if plain.len() >= target_len {
            break;
        }
        let seg_le = (seg_idx as u32).to_le_bytes();
        let iv = generate_agile_iv(key_data.hash_algorithm, &key_data.salt_value, Some(&seg_le));
        let dec = aes_cbc_decrypt_blocks(&aes, &iv, chunk)?;
        let need = target_len - plain.len();
        let take = need.min(dec.len());
        plain.extend_from_slice(&dec[..take]);
    }
    if plain.len() != target_len {
        return Err(CryptoError::TruncatedEncryptedPackage);
    }
    Ok(plain)
}

/// Caller-supplied entropy material for deterministic or CSPRNG-seeded Agile package encryption.
#[derive(Debug, Clone)]
pub struct AgileEntropy {
    pub key_data_salt: [u8; 16],
    pub password_salt: [u8; 16],
    pub verifier_input: [u8; 16],
    pub secret_key: Vec<u8>,
    pub hmac_key: Vec<u8>,
}

impl AgileEntropy {
    /// Derives domain-separated entropy material from a 32-byte seed via SHA-512 CTR expansion.
    pub fn from_seed(seed: &[u8; 32], profile: AgileEncryptionProfile) -> Self {
        let expand = |label: &[u8], len: usize| -> Vec<u8> {
            let mut out = Vec::with_capacity(len);
            let mut ctr = 0u32;
            while out.len() < len {
                let mut h = Sha512::new();
                h.update(seed);
                h.update(label);
                h.update(&ctr.to_le_bytes());
                let blk = h.finalize();
                let take = (len - out.len()).min(blk.len());
                out.extend_from_slice(&blk[..take]);
                ctr += 1;
            }
            out
        };

        let mut key_data_salt = [0u8; 16];
        key_data_salt.copy_from_slice(&expand(b"xlsx6-agile-kd-salt", 16));
        let mut password_salt = [0u8; 16];
        password_salt.copy_from_slice(&expand(b"xlsx6-agile-pw-salt", 16));
        let mut verifier_input = [0u8; 16];
        verifier_input.copy_from_slice(&expand(b"xlsx6-agile-verifier", 16));
        let secret_key = expand(b"xlsx6-agile-secret-key", profile.key_bits / 8);
        let hmac_key = expand(b"xlsx6-agile-hmac-key", profile.hash_algorithm.digest_len());

        Self {
            key_data_salt,
            password_salt,
            verifier_input,
            secret_key,
            hmac_key,
        }
    }
}

/// Output of Agile encryption: both streams ready for OLE2 CFB packaging.
#[derive(Debug, Clone)]
pub struct AgileEncryptedStreams {
    pub info: AgileEncryptionInfo,
    pub encryption_info_stream: Vec<u8>,
    pub encrypted_package_stream: Vec<u8>,
}

/// High-level end-to-end Agile encryptor: derives password keys, wraps the secret key,
/// encrypts `plaintext` into 4096-byte segments, computes HMAC integrity, and builds
/// the binary `EncryptionInfo` stream.
pub fn encrypt_agile_streams(
    plaintext: &[u8],
    password: &str,
    profile: AgileEncryptionProfile,
    entropy: &AgileEntropy,
) -> Result<AgileEncryptedStreams, CryptoError> {
    if !matches!(profile.key_bits, 128 | 192 | 256) {
        return Err(CryptoError::UnsupportedAlgorithm(
            "AES keyBits must be 128, 192, or 256",
        ));
    }
    let key_len = profile.key_bits / 8;
    let hash_len = profile.hash_algorithm.digest_len();
    if entropy.secret_key.len() != key_len {
        return Err(CryptoError::InvalidKeyLength(entropy.secret_key.len()));
    }
    if entropy.hmac_key.len() != hash_len {
        return Err(CryptoError::InvalidKeyLength(entropy.hmac_key.len()));
    }

    let key_data = AgileKeyData {
        salt_size: 16,
        block_size: 16,
        key_bits: profile.key_bits,
        hash_size: hash_len,
        cipher_algorithm: AgileCipherAlgorithm::Aes,
        cipher_chaining: AgileChainingMode::ChainingModeCbc,
        hash_algorithm: profile.hash_algorithm,
        salt_value: entropy.key_data_salt.to_vec(),
    };

    // 1. Encrypt package stream
    let encrypted_package_stream =
        encrypt_agile_package_stream(&key_data, &entropy.secret_key, plaintext)?;

    // 2. Compute HMAC dataIntegrity over EncryptedPackage (including 8-byte length prefix)
    let raw_hmac = hmac_compute(
        profile.hash_algorithm,
        &entropy.hmac_key,
        &encrypted_package_stream,
    );
    let doc_aes = AesKey::new(&entropy.secret_key)?;
    let iv_hmac_key = generate_agile_iv(
        profile.hash_algorithm,
        &key_data.salt_value,
        Some(&BLOCK_KEY_HMAC_KEY),
    );
    let encrypted_hmac_key = aes_cbc_encrypt_blocks(
        &doc_aes,
        &iv_hmac_key,
        &zero_pad_to_block(&entropy.hmac_key, 16),
    )?;
    let iv_hmac_val = generate_agile_iv(
        profile.hash_algorithm,
        &key_data.salt_value,
        Some(&BLOCK_KEY_HMAC_VALUE),
    );
    let encrypted_hmac_value =
        aes_cbc_encrypt_blocks(&doc_aes, &iv_hmac_val, &zero_pad_to_block(&raw_hmac, 16))?;
    let data_integrity = AgileDataIntegrity {
        encrypted_hmac_key,
        encrypted_hmac_value,
    };

    // 3. Password key derivation, verifier encryption, and secret key wrapping
    let mut spun = derive_agile_spun_hash(
        profile.hash_algorithm,
        &entropy.password_salt,
        password,
        profile.spin_count,
    );
    let pw_iv = generate_agile_iv(profile.hash_algorithm, &entropy.password_salt, None);

    let mut k_vi = derive_agile_block_key(
        profile.hash_algorithm,
        &spun,
        &BLOCK_KEY_VERIFIER_HASH_INPUT,
        profile.key_bits,
    );
    let aes_vi = AesKey::new(&k_vi)?;
    zeroize_bytes(&mut k_vi);
    let encrypted_verifier_hash_input =
        aes_cbc_encrypt_blocks(&aes_vi, &pw_iv, &entropy.verifier_input)?;

    let verifier_hash = profile.hash_algorithm.hash(&entropy.verifier_input);
    let mut k_vv = derive_agile_block_key(
        profile.hash_algorithm,
        &spun,
        &BLOCK_KEY_VERIFIER_HASH_VALUE,
        profile.key_bits,
    );
    let aes_vv = AesKey::new(&k_vv)?;
    zeroize_bytes(&mut k_vv);
    let encrypted_verifier_hash_value =
        aes_cbc_encrypt_blocks(&aes_vv, &pw_iv, &zero_pad_to_block(&verifier_hash, 16))?;

    let mut k_ek = derive_agile_block_key(
        profile.hash_algorithm,
        &spun,
        &BLOCK_KEY_ENCRYPTED_KEY_VALUE,
        profile.key_bits,
    );
    zeroize_bytes(&mut spun);
    let aes_ek = AesKey::new(&k_ek)?;
    zeroize_bytes(&mut k_ek);
    let encrypted_key_value =
        aes_cbc_encrypt_blocks(&aes_ek, &pw_iv, &zero_pad_to_block(&entropy.secret_key, 16))?;

    let password_encryptor = AgilePasswordKeyEncryptor {
        spin_count: profile.spin_count,
        salt_size: 16,
        block_size: 16,
        key_bits: profile.key_bits,
        hash_size: hash_len,
        cipher_algorithm: AgileCipherAlgorithm::Aes,
        cipher_chaining: AgileChainingMode::ChainingModeCbc,
        hash_algorithm: profile.hash_algorithm,
        salt_value: entropy.password_salt.to_vec(),
        encrypted_verifier_hash_input,
        encrypted_verifier_hash_value,
        encrypted_key_value,
    };

    let info = AgileEncryptionInfo {
        key_data,
        data_integrity: Some(data_integrity),
        password_encryptor,
    };
    let encryption_info_stream = build_agile_encryption_info_stream(&info);

    Ok(AgileEncryptedStreams {
        info,
        encryption_info_stream,
        encrypted_package_stream,
    })
}

/// High-level end-to-end Agile decryptor: parses `EncryptionInfo`, verifies password,
/// unwraps secret key, verifies HMAC integrity (Fail-Closed), and decrypts all 4096-byte segments.
pub fn decrypt_agile_streams(
    encryption_info_stream: &[u8],
    encrypted_package_stream: &[u8],
    password: &str,
    limits: AgileCryptoLimits,
) -> Result<Vec<u8>, CryptoError> {
    let info = parse_agile_encryption_info(encryption_info_stream, limits)?;
    let mut secret_key = verify_password_and_unwrap_key(&info, password)?;
    let integrity_res = verify_agile_data_integrity(&info, &secret_key, encrypted_package_stream);
    if let Err(e) = integrity_res {
        zeroize_bytes(&mut secret_key);
        return Err(e);
    }
    let plain_res = decrypt_agile_package_stream(
        &info.key_data,
        &secret_key,
        encrypted_package_stream,
        limits,
    );
    zeroize_bytes(&mut secret_key);
    plain_res
}

// ---------------------------------------------------------------------------
// Minimal Pure-Rust OLE2 MS-CFB v3 Container Writer & Reader
// ---------------------------------------------------------------------------
// Packages `EncryptionInfo` and `EncryptedPackage` streams into a valid Microsoft Compound
// File Binary (v3, 512-byte sectors) file so encrypted `.xlsx` containers roundtrip cleanly.

const CFB_SECTOR_SIZE: usize = 512;
const CFB_FREESECT: u32 = 0xFFFF_FFFF;
const CFB_ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const CFB_FATSECT: u32 = 0xFFFF_FFFD;
const CFB_NOSTREAM: u32 = 0xFFFF_FFFF;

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
fn write_cfb_dir_entry(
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

fn cfb_sector_slice(bytes: &[u8], sector_size: usize, sect: u32) -> Result<&[u8], CryptoError> {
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

fn read_cfb_chain(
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

// ---------------------------------------------------------------------------
// NIST CAVP, RFC 4231, FIPS-197 & Agile End-to-End Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_to_bytes(hex: &str) -> Vec<u8> {
        let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(clean.len() % 2, 0);
        let mut out = Vec::with_capacity(clean.len() / 2);
        let bytes = clean.as_bytes();
        for i in (0..bytes.len()).step_by(2) {
            let s = std::str::from_utf8(&bytes[i..i + 2]).expect("ascii hex");
            out.push(u8::from_str_radix(s, 16).expect("valid hex byte"));
        }
        out
    }

    #[test]
    fn nist_cavp_sha256_sha384_sha512_and_sha1_vectors() {
        // SHA-256 ("")
        assert_eq!(
            Sha256::digest(b"").as_slice(),
            hex_to_bytes("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
                .as_slice()
        );
        // SHA-256 ("abc")
        assert_eq!(
            Sha256::digest(b"abc").as_slice(),
            hex_to_bytes("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
                .as_slice()
        );
        // SHA-256 448-bit 2-block vector
        assert_eq!(
            Sha256::digest(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").as_slice(),
            hex_to_bytes("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")
                .as_slice()
        );

        // SHA-512 ("abc")
        assert_eq!(
            Sha512::digest(b"abc").as_slice(),
            hex_to_bytes(
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
                 2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
            )
            .as_slice()
        );
        // SHA-512 896-bit 2-block vector
        assert_eq!(
            Sha512::digest(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmno\
                  ijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            )
            .as_slice(),
            hex_to_bytes(
                "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018\
                 501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"
            )
            .as_slice()
        );

        // SHA-384 ("abc")
        assert_eq!(
            Sha384::digest(b"abc").as_slice(),
            hex_to_bytes(
                "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed\
                 8086072ba1e7cc2358baeca134c825a7"
            )
            .as_slice()
        );

        // SHA-1 ("abc")
        assert_eq!(
            Sha1::digest(b"abc").as_slice(),
            hex_to_bytes("a9993e364706816aba3e25717850c26c9cd0d89d").as_slice()
        );
    }

    #[test]
    fn rfc_4231_hmac_sha256_and_hmac_sha512_test_vectors() {
        // Test Case 1
        let key1 = [0x0Bu8; 20];
        let data1 = b"Hi There";
        assert_eq!(
            HmacSha256::mac(&key1, data1).as_slice(),
            hex_to_bytes("b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7")
                .as_slice()
        );
        assert_eq!(
            HmacSha512::mac(&key1, data1).as_slice(),
            hex_to_bytes(
                "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cde\
                 daa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"
            )
            .as_slice()
        );

        // Test Case 2 ("Jefe")
        assert!(HmacSha256::verify_ct(
            b"Jefe",
            b"what do ya want for nothing?",
            &hex_to_bytes("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
        ));
        assert!(HmacSha512::verify_ct(
            b"Jefe",
            b"what do ya want for nothing?",
            &hex_to_bytes(
                "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea250554\
                 9758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"
            )
        ));

        // Test Case 6: Key longer than block size (131 bytes of 0xAA)
        let long_key = [0xAAu8; 131];
        let data6 = b"Test Using Larger Than Block-Size Key - Hash Key First";
        assert!(HmacSha256::verify_ct(
            &long_key,
            data6,
            &hex_to_bytes("60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54")
        ));
        assert!(HmacSha512::verify_ct(
            &long_key,
            data6,
            &hex_to_bytes(
                "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f352\
                 6b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598"
            )
        ));
    }

    #[test]
    fn fips_197_appendix_c_aes_128_192_256_and_cbc_pkcs7_vectors() {
        let pt: [u8; 16] = hex_to_bytes("00112233445566778899aabbccddeeff")
            .try_into()
            .expect("16 bytes");

        // AES-128
        let k128 = AesKey::new(&hex_to_bytes("000102030405060708090a0b0c0d0e0f")).expect("aes128");
        let ct128 = k128.encrypt_block(&pt);
        assert_eq!(
            ct128.as_slice(),
            hex_to_bytes("69c4e0d86a7b0430d8cdb78070b4c55a").as_slice()
        );
        assert_eq!(k128.decrypt_block(&ct128), pt);

        // AES-192
        let k192 = AesKey::new(&hex_to_bytes(
            "000102030405060708090a0b0c0d0e0f1011121314151617",
        ))
        .expect("aes192");
        let ct192 = k192.encrypt_block(&pt);
        assert_eq!(
            ct192.as_slice(),
            hex_to_bytes("dda97ca4864cdfe06eaf70a0ec0d7191").as_slice()
        );
        assert_eq!(k192.decrypt_block(&ct192), pt);

        // AES-256
        let k256 = AesKey::new(&hex_to_bytes(
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
        ))
        .expect("aes256");
        let ct256 = k256.encrypt_block(&pt);
        assert_eq!(
            ct256.as_slice(),
            hex_to_bytes("8ea2b7ca516745bfeafc49904b496089").as_slice()
        );
        assert_eq!(k256.decrypt_block(&ct256), pt);

        // NIST SP 800-38A F.2.1 CBC-AES128
        let cbc_key = AesKey::new(&hex_to_bytes("2b7e151628aed2a6abf7158809cf4f3c")).expect("cbc");
        let iv: [u8; 16] = hex_to_bytes("000102030405060708090a0b0c0d0e0f")
            .try_into()
            .expect("iv");
        let cbc_pt = hex_to_bytes(
            "6bc1bee22e409f96e93d7e117393172a\
             ae2d8a571e03ac9c9eb76fac45af8e51",
        );
        let cbc_ct = aes_cbc_encrypt_blocks(&cbc_key, &iv, &cbc_pt).expect("enc");
        assert_eq!(
            cbc_ct,
            hex_to_bytes(
                "7649abac8119b246cee98e9b12e9197d\
                 5086cb9b507219ee95db113a917678b2"
            )
        );
        assert_eq!(
            aes_cbc_decrypt_blocks(&cbc_key, &iv, &cbc_ct).expect("dec"),
            cbc_pt
        );

        // PKCS#7 roundtrip + tampered padding rejection
        for msg_len in [0usize, 1, 15, 16, 17, 31, 32] {
            let msg: Vec<u8> = (0..msg_len).map(|i| (i * 7 + 3) as u8).collect();
            let enc = aes_cbc_encrypt_pkcs7(&k256, &iv, &msg).expect("pkcs7 enc");
            assert_eq!(
                aes_cbc_decrypt_pkcs7(&k256, &iv, &enc).expect("pkcs7 dec"),
                msg
            );

            let mut tampered = enc.clone();
            let last = tampered.len() - 1;
            tampered[last] ^= 0x01;
            assert_eq!(
                aes_cbc_decrypt_pkcs7(&k256, &iv, &tampered),
                Err(CryptoError::InvalidPkcs7Padding)
            );
        }
    }

    #[test]
    fn agile_encryption_end_to_end_roundtrip_tamper_and_ole2_cfb() {
        // Test across empty, sub-block, exact-4096-segment, and multi-segment (10,123 bytes) payloads
        // for both AES-128/SHA-256 and AES-256/SHA-512 profiles!
        let profiles = [
            AgileEncryptionProfile {
                key_bits: 128,
                hash_algorithm: HashAlgorithm::Sha256,
                spin_count: 64, // fast spin count for unit test throughput
            },
            AgileEncryptionProfile {
                key_bits: 256,
                hash_algorithm: HashAlgorithm::Sha512,
                spin_count: 128,
            },
        ];
        let seed = [0x42u8; 32];
        let password = "Correct-Horse-Battery-Staple-한글!";
        let limits = AgileCryptoLimits::default();

        for profile in profiles {
            let entropy = AgileEntropy::from_seed(&seed, profile);
            for payload_len in [0usize, 13, 4096, 10_123] {
                let payload: Vec<u8> = (0..payload_len)
                    .map(|i| ((i * 31 + 17) & 0xFF) as u8)
                    .collect();

                let enc = encrypt_agile_streams(&payload, password, profile, &entropy)
                    .expect("agile encrypt");

                // 1. Direct stream decrypt succeeds
                let dec = decrypt_agile_streams(
                    &enc.encryption_info_stream,
                    &enc.encrypted_package_stream,
                    password,
                    limits,
                )
                .expect("agile decrypt");
                assert_eq!(dec, payload);

                // 2. Wrong password rejected Fail-Closed
                assert_eq!(
                    decrypt_agile_streams(
                        &enc.encryption_info_stream,
                        &enc.encrypted_package_stream,
                        "wrong-password",
                        limits,
                    ),
                    Err(CryptoError::WrongPassword)
                );

                // 3. Single-bit ciphertext tamper caught by HMAC integrity verifier
                let mut tampered_pkg = enc.encrypted_package_stream.clone();
                let flip_idx = tampered_pkg.len() - 1;
                tampered_pkg[flip_idx] ^= 0x80;
                assert_eq!(
                    decrypt_agile_streams(
                        &enc.encryption_info_stream,
                        &tampered_pkg,
                        password,
                        limits,
                    ),
                    Err(CryptoError::IntegrityCheckFailed)
                );

                // 4. Full OLE2 MS-CFB container roundtrip
                let ole2 = write_agile_ole2_container(
                    &enc.encryption_info_stream,
                    &enc.encrypted_package_stream,
                )
                .expect("write ole2");
                assert_eq!(&ole2[..8], &OLE2_CFB_MAGIC);
                let (out_info, out_pkg) =
                    read_agile_ole2_container(&ole2, limits).expect("read ole2");
                let dec2 = decrypt_agile_streams(&out_info, &out_pkg, password, limits)
                    .expect("decrypt from ole2");
                assert_eq!(dec2, payload);
            }
        }
    }

    #[test]
    fn agile_parser_rejects_excessive_spin_count_and_dtd_xxe() {
        let profile = AgileEncryptionProfile {
            key_bits: 256,
            hash_algorithm: HashAlgorithm::Sha512,
            spin_count: 500,
        };
        let entropy = AgileEntropy::from_seed(&[7u8; 32], profile);
        let enc = encrypt_agile_streams(b"hello", "pw", profile, &entropy).expect("enc");

        let tight = AgileCryptoLimits {
            max_spin_count: 100,
            ..AgileCryptoLimits::default()
        };
        assert_eq!(
            parse_agile_encryption_info(&enc.encryption_info_stream, tight),
            Err(CryptoError::SecurityLimitExceeded(
                "spinCount exceeds max_spin_count limit"
            ))
        );

        let xxe_xml = "<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><encryption/>";
        assert!(matches!(
            parse_agile_encryption_info_xml(xxe_xml, AgileCryptoLimits::default()),
            Err(CryptoError::MalformedEncryptionInfoXml(_))
        ));
    }
}
