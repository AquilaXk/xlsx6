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
#[non_exhaustive]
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

impl AgileCryptoLimits {
    /// Returns the default Fail-Closed Agile crypto limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns stricter Fail-Closed Agile crypto limits (`max_spin_count = 1_000_000`).
    pub fn strict() -> Self {
        Self {
            max_spin_count: 1_000_000,
            max_info_xml_bytes: 256 * 1024,
            max_plaintext_bytes: 512 * 1024 * 1024,
            max_xml_depth: 32,
        }
    }

    /// Caps the maximum allowed KDF `spinCount` when parsing `EncryptionInfo`.
    pub fn with_max_spin_count(mut self, max_spin_count: u32) -> Self {
        self.max_spin_count = max_spin_count;
        self
    }

    /// Sets the maximum allowed `EncryptionInfo` XML byte length.
    pub fn with_max_info_xml_bytes(mut self, max_info_xml_bytes: usize) -> Self {
        self.max_info_xml_bytes = max_info_xml_bytes;
        self
    }

    /// Sets the maximum allowed decrypted `EncryptedPackage` byte length.
    pub fn with_max_plaintext_bytes(mut self, max_plaintext_bytes: usize) -> Self {
        self.max_plaintext_bytes = max_plaintext_bytes;
        self
    }

    /// Sets the maximum allowed XML nesting depth in `EncryptionInfo`.
    pub fn with_max_xml_depth(mut self, max_xml_depth: usize) -> Self {
        self.max_xml_depth = max_xml_depth;
        self
    }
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
#[non_exhaustive]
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

mod aes_b64;
mod hash_hmac;
mod ole2_cfb;
#[cfg(test)]
mod tests;
mod xml_info;

use aes_b64::zero_pad_to_block;
pub use aes_b64::{
    aes_cbc_decrypt_blocks, aes_cbc_decrypt_pkcs7, aes_cbc_encrypt_blocks, aes_cbc_encrypt_pkcs7,
    base64_decode, base64_encode, AesKey,
};
pub use hash_hmac::{
    hmac_compute, HashAlgorithm, HmacSha256, HmacSha512, Sha1, Sha256, Sha384, Sha512,
};
pub use ole2_cfb::{read_agile_ole2_container, write_agile_ole2_container};
pub use xml_info::{
    build_agile_encryption_info_stream, build_agile_encryption_info_xml,
    parse_agile_encryption_info, parse_agile_encryption_info_xml, AgileChainingMode,
    AgileCipherAlgorithm, AgileDataIntegrity, AgileEncryptionInfo, AgileEncryptionProfile,
    AgileKeyData, AgilePasswordKeyEncryptor,
};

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

/// Encrypts a plaintext OOXML ZIP archive into a self-contained Agile-encrypted OLE2 CFB container.
pub fn encrypt_agile_ooxml_bytes(
    zip_bytes: &[u8],
    password: &str,
    profile: AgileEncryptionProfile,
    entropy: &AgileEntropy,
) -> Result<Vec<u8>, CryptoError> {
    let streams = encrypt_agile_streams(zip_bytes, password, profile, entropy)?;
    write_agile_ole2_container(
        &streams.encryption_info_stream,
        &streams.encrypted_package_stream,
    )
}

/// Decrypts an Agile-encrypted OLE2 CFB container into plaintext OOXML ZIP bytes, enforcing
/// `limits` (including `max_spin_count`, `max_info_xml_bytes`, and `max_plaintext_bytes`).
pub fn decrypt_agile_ooxml_bytes(
    ole2_bytes: &[u8],
    password: &str,
    limits: AgileCryptoLimits,
) -> Result<Vec<u8>, CryptoError> {
    let (info_stream, pkg_stream) = read_agile_ole2_container(ole2_bytes, limits)?;
    decrypt_agile_streams(&info_stream, &pkg_stream, password, limits)
}
