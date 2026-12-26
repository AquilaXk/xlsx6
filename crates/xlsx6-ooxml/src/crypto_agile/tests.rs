#[cfg(test)]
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
        hex_to_bytes("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855").as_slice()
    );
    // SHA-256 ("abc")
    assert_eq!(
        Sha256::digest(b"abc").as_slice(),
        hex_to_bytes("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").as_slice()
    );
    // SHA-256 448-bit 2-block vector
    assert_eq!(
        Sha256::digest(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").as_slice(),
        hex_to_bytes("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1").as_slice()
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
        hex_to_bytes("b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7").as_slice()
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
                decrypt_agile_streams(&enc.encryption_info_stream, &tampered_pkg, password, limits,),
                Err(CryptoError::IntegrityCheckFailed)
            );

            // 4. Full OLE2 MS-CFB container roundtrip
            let ole2 = write_agile_ole2_container(
                &enc.encryption_info_stream,
                &enc.encrypted_package_stream,
            )
            .expect("write ole2");
            assert_eq!(&ole2[..8], &OLE2_CFB_MAGIC);
            let (out_info, out_pkg) = read_agile_ole2_container(&ole2, limits).expect("read ole2");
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

#[test]
fn strict_agile_crypto_limits_and_ooxml_bytes_roundtrip() {
    let strict = AgileCryptoLimits::strict();
    assert_eq!(strict.max_spin_count, 1_000_000);

    let custom = AgileCryptoLimits::new().with_max_spin_count(1_000_000);
    assert_eq!(custom.max_spin_count, 1_000_000);

    // Reject spinCount = 1_000_001 under strict 1_000_000 cap
    let profile_low = AgileEncryptionProfile {
        key_bits: 128,
        hash_algorithm: HashAlgorithm::Sha256,
        spin_count: 16,
    };
    let entropy = AgileEntropy::from_seed(&[0x42u8; 32], profile_low);
    let mut enc =
        encrypt_agile_streams(b"PK\x03\x04demo", "s3cr3t", profile_low, &entropy).expect("encrypt");
    enc.info.password_encryptor.spin_count = 1_000_001;
    let hi_stream = build_agile_encryption_info_stream(&enc.info);
    assert_eq!(
        parse_agile_encryption_info(&hi_stream, strict),
        Err(CryptoError::SecurityLimitExceeded(
            "spinCount exceeds max_spin_count limit"
        ))
    );

    // End-to-end encrypt_agile_ooxml_bytes / decrypt_agile_ooxml_bytes roundtrip
    let payload = b"PK\x03\x04sample-ooxml-zip-bytes";
    let ole2 = encrypt_agile_ooxml_bytes(payload, "s3cr3t", profile_low, &entropy)
        .expect("encrypt ooxml bytes");
    let plain = decrypt_agile_ooxml_bytes(&ole2, "s3cr3t", strict).expect("decrypt ooxml bytes");
    assert_eq!(plain.as_slice(), payload);
}
