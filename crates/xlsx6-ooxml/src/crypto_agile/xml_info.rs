use super::*;

// ---------------------------------------------------------------------------
// MS-OFFCRYPTO Agile EncryptionInfo Model, Parser & Canonical Builder
// ---------------------------------------------------------------------------

/// Supported Agile cipher algorithms (AES only; RC2/DES rejected Fail-Closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
#[non_exhaustive]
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

pub(super) fn find_attr_value<'a>(attrs_raw: &'a str, target: &str) -> Option<&'a str> {
    for (_raw_k, local_k, val) in iter_xml_attrs(attrs_raw) {
        if local_k == target {
            return Some(val);
        }
    }
    None
}

pub(super) fn parse_usize_attr(attrs_raw: &str, name: &'static str) -> Result<usize, CryptoError> {
    let raw = find_attr_value(attrs_raw, name).ok_or(CryptoError::MalformedEncryptionInfoXml(
        "missing numeric attribute",
    ))?;
    raw.trim()
        .parse::<usize>()
        .map_err(|_| CryptoError::MalformedEncryptionInfoXml("invalid numeric attribute"))
}

pub(super) fn parse_key_data_attrs(attrs_raw: &str) -> Result<AgileKeyData, CryptoError> {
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

pub(super) fn parse_data_integrity_attrs(
    attrs_raw: &str,
) -> Result<AgileDataIntegrity, CryptoError> {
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

pub(super) fn parse_password_encryptor_attrs(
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

pub(super) fn validate_cipher_params(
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
