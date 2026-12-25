#![forbid(unsafe_code)]

//! Comprehensive security, codec, crypto, streaming SAX, and structural diff test suite for `xlsx6-ooxml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use xlsx6_grid::{
    CalcPrSpec, CellAddr, CellRect, CellValue, HyperlinkSpec, HyperlinkTarget, SparseSheet,
    StoredCell, StyleId, StyleRegistry, WorkbookViewSpec,
};
use xlsx6_ooxml::crypto_agile::{
    aes_cbc_decrypt_pkcs7, aes_cbc_encrypt_pkcs7, base64_decode, base64_encode, ct_eq,
    decrypt_agile_streams, encrypt_agile_streams, read_agile_ole2_container,
    write_agile_ole2_container, AesKey, AgileCryptoLimits, AgileEncryptionProfile, AgileEntropy,
    CryptoError,
};
use xlsx6_ooxml::hyperlinks_xml::{
    parse_worksheet_hyperlinks, prepare_worksheet_hyperlink_rids, write_worksheet_hyperlinks_xml,
};
use xlsx6_ooxml::swar_lexer::{
    count_byte_swar, find_any_2_swar, find_any_3_swar, find_any_4_swar, find_byte_swar,
    find_xml_lt_swar, find_xml_special_swar, find_xml_tag_end_swar, is_all_ascii_swar,
    parse_csv_records_swar, scan_xml_for_bang_swar,
};
use xlsx6_ooxml::zip_opc::{
    read_opc_zip, read_opc_zip_with_limits, write_opc_zip, ZipSecurityLimits,
};
use xlsx6_ooxml::{
    compare_xlsx_bytes, decode_xlsx, deflate_compress, deflate_decompress,
    deflate_decompress_bounded, encode_xlsx_with_schema, reject_dtd_and_entities, DeflateError,
    DiffOptions, OoxmlError, StreamCell, StreamRow, StreamSheetFooter, StreamSheetMetadata,
    StreamingSaxLimits, StreamingSheetReader, StreamingSheetWriter, XmlEvent, XmlTokenReader,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn minimal_sheet() -> SparseSheet {
    let mut sh = SparseSheet::new("Data");
    sh.set_cell(
        CellAddr::from_a1("A1").unwrap(),
        StoredCell {
            raw_formula: None,
            value: CellValue::Text("Item".into()),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    sh.set_cell(
        CellAddr::from_a1("B1").unwrap(),
        StoredCell {
            raw_formula: None,
            value: CellValue::Number(42.5),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    sh
}

fn encode_simple(sheets: &[SparseSheet]) -> Vec<u8> {
    encode_xlsx_with_schema(
        sheets,
        &StyleRegistry::default(),
        false,
        &CalcPrSpec::default(),
        &WorkbookViewSpec::default(),
        &[],
        &[],
        &[],
        false,
        &BTreeMap::new(),
    )
}

#[test]
fn zip_opc_roundtrip_preserves_parts() {
    let mut parts = BTreeMap::new();
    parts.insert("xl/workbook.xml".to_owned(), b"<workbook/>".to_vec());
    parts.insert(
        "xl/worksheets/sheet1.xml".to_owned(),
        b"<worksheet/>".to_vec(),
    );
    let zip = write_opc_zip(&parts);
    let read = read_opc_zip(&zip).expect("read valid OPC zip");
    assert_eq!(read.len(), 2);
    assert_eq!(read["xl/workbook.xml"], b"<workbook/>");
    assert_eq!(read["xl/worksheets/sheet1.xml"], b"<worksheet/>");
}

#[test]
fn zip_opc_rejects_path_traversal_fail_closed() {
    let mut evil_parts = BTreeMap::new();
    evil_parts.insert("../etc/passwd".to_owned(), b"root".to_vec());
    let evil_zip = write_opc_zip(&evil_parts);
    assert!(matches!(
        read_opc_zip(&evil_zip),
        Err(OoxmlError::UnsafeZipPath(_))
    ));
}

#[test]
fn zip_opc_rejects_drive_letter_unc_control_and_traversal_paths() {
    for evil in [
        "C:/Windows/System32/cmd.exe",
        "//evil-server/share/payload.xml",
        "xl\\..\\secret.xml",
        "xl/\x01bad.xml",
    ] {
        let mut parts = BTreeMap::new();
        parts.insert(evil.to_owned(), b"x".to_vec());
        assert!(
            matches!(
                read_opc_zip(&write_opc_zip(&parts)),
                Err(OoxmlError::UnsafeZipPath(_))
            ),
            "path '{evil}' must be rejected as UnsafeZipPath"
        );
    }
}

#[test]
fn zip_opc_enforces_entry_count_and_crc32_limits() {
    let mut parts = BTreeMap::new();
    parts.insert("xl/a.xml".to_owned(), b"<a/>".to_vec());
    parts.insert("xl/b.xml".to_owned(), b"<b/>".to_vec());
    let zip = write_opc_zip(&parts);

    let tight = ZipSecurityLimits {
        max_entries: 1,
        ..ZipSecurityLimits::default()
    };
    assert!(matches!(
        read_opc_zip_with_limits(&zip, &tight),
        Err(OoxmlError::ZipLimitExceeded(_))
    ));

    let mut bad_crc = zip.clone();
    if let Some(pos) = bad_crc.windows(4).position(|w| w == b"<a/>") {
        bad_crc[pos] ^= 0xFF;
    }
    assert!(read_opc_zip(&bad_crc).is_err());
}

#[test]
fn deflate_roundtrip_compresses_and_restores_payload() {
    let payload = b"The quick brown fox jumps over the lazy dog. ".repeat(400);
    let comp = deflate_compress(&payload);
    assert!(comp.len() < payload.len() / 5);
    let dec = deflate_decompress(&comp).expect("decompress valid deflate");
    assert_eq!(dec, payload);
}

#[test]
fn deflate_bounded_rejects_zip_bomb_fail_closed() {
    let payload = vec![b'A'; 64 * 1024];
    let comp = deflate_compress(&payload);
    let err = deflate_decompress_bounded(&comp, 512).unwrap_err();
    assert_eq!(err, DeflateError::OutputLimitExceeded);
}

#[test]
fn deflate_rejects_corrupt_and_truncated_streams() {
    assert!(deflate_decompress(&[]).is_err());
    assert!(deflate_decompress(&[0xFF, 0xFF, 0xFF]).is_err());
}

#[test]
fn xml_security_rejects_doctype_and_entity_declarations() {
    assert!(reject_dtd_and_entities("<worksheet><sheetData/></worksheet>").is_ok());
    assert!(reject_dtd_and_entities(
        "<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><a/>"
    )
    .is_err());
    assert!(reject_dtd_and_entities("<!ENTITY lol \"lol\">").is_err());
}

#[test]
fn xml_token_reader_enforces_max_nesting_depth() {
    let deep = format!("{}{}", "<a>".repeat(200), "</a>".repeat(200));
    let mut reader = XmlTokenReader::with_max_depth(&deep, 64).expect("init reader");
    let mut saw_err = false;
    loop {
        match reader.next_event() {
            Ok(XmlEvent::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                saw_err = true;
                break;
            }
        }
    }
    assert!(saw_err, "excessive XML nesting depth must fail closed");
}

#[test]
fn aes_256_cbc_pkcs7_and_base64_and_ct_eq_roundtrip() {
    let key = AesKey::new(&[0x42u8; 32]).expect("AES-256 key");
    let iv = [0x11u8; 16];
    let plain = b"Sensitive financial spreadsheet payload 2026!";
    let ct = aes_cbc_encrypt_pkcs7(&key, &iv, plain).expect("encrypt AES-256-CBC");
    let pt = aes_cbc_decrypt_pkcs7(&key, &iv, &ct).expect("decrypt AES-256-CBC");
    assert_eq!(pt, plain);

    // Tampered padding rejected
    let mut bad_ct = ct.clone();
    let last = bad_ct.len() - 1;
    bad_ct[last] ^= 0x01;
    assert!(aes_cbc_decrypt_pkcs7(&key, &iv, &bad_ct).is_err());

    let b64 = base64_encode(plain);
    assert_eq!(base64_decode(&b64).unwrap(), plain);
    assert!(ct_eq(b"secret", b"secret"));
    assert!(!ct_eq(b"secret", b"secreT"));
    assert!(!ct_eq(b"secret", b"sec"));
}

#[test]
fn agile_encryption_aes256_sha512_ole2_roundtrip_and_wrong_password() {
    let xlsx = encode_simple(&[minimal_sheet()]);
    let profile = AgileEncryptionProfile {
        spin_count: 1_000,
        ..AgileEncryptionProfile::AES256_SHA512
    };
    let entropy = AgileEntropy::from_seed(&[0x5Au8; 32], profile);
    let streams = encrypt_agile_streams(&xlsx, "S3cr3tP@ss!", profile, &entropy)
        .expect("encrypt Agile streams");
    let ole2 = write_agile_ole2_container(
        &streams.encryption_info_stream,
        &streams.encrypted_package_stream,
    )
    .expect("write OLE2");

    assert!(matches!(
        decode_xlsx(&ole2),
        Err(OoxmlError::EncryptedOle2Container)
    ));

    let limits = AgileCryptoLimits::default();
    let (info_s, pkg_s) = read_agile_ole2_container(&ole2, limits).expect("read OLE2");
    let dec = decrypt_agile_streams(&info_s, &pkg_s, "S3cr3tP@ss!", limits)
        .expect("decrypt with right password");
    assert_eq!(dec, xlsx);

    let wrong = decrypt_agile_streams(&info_s, &pkg_s, "WrongPassword!", limits).unwrap_err();
    assert!(matches!(wrong, CryptoError::WrongPassword));
}

#[test]
fn agile_encryption_aes128_sha256_detects_hmac_tampering() {
    let xlsx = encode_simple(&[minimal_sheet()]);
    let profile = AgileEncryptionProfile {
        spin_count: 1_000,
        ..AgileEncryptionProfile::AES128_SHA256
    };
    let entropy = AgileEntropy::from_seed(&[0x33u8; 32], profile);
    let streams = encrypt_agile_streams(&xlsx, "Pass128!", profile, &entropy).unwrap();
    let mut tampered = streams.encrypted_package_stream.clone();
    let idx = tampered.len() - 1;
    tampered[idx] ^= 0x80;

    let err = decrypt_agile_streams(
        &streams.encryption_info_stream,
        &tampered,
        "Pass128!",
        AgileCryptoLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err, CryptoError::IntegrityCheckFailed));
}

#[test]
fn streaming_sax_writer_and_reader_inline_roundtrip() {
    let mut xml_buf = Vec::new();
    let mut writer = StreamingSheetWriter::new_inline(&mut xml_buf);
    writer.begin_sheet(&StreamSheetMetadata::default()).unwrap();
    for r in 1..=25u32 {
        writer
            .write_row(&StreamRow {
                row_index: r,
                height: Some(15.0),
                custom_height: true,
                hidden: false,
                outline_level: 0,
                cells: vec![
                    StreamCell {
                        addr: CellAddr::new(r, 1).unwrap(),
                        style: StyleId(0),
                        value: CellValue::Text(format!("Row-{r}")),
                        formula: None,
                        raw_sst_index: None,
                    },
                    StreamCell {
                        addr: CellAddr::new(r, 2).unwrap(),
                        style: StyleId(0),
                        value: CellValue::Number((r as f64) * 10.5),
                        formula: None,
                        raw_sst_index: None,
                    },
                ],
            })
            .unwrap();
    }
    let (_, wstats) = writer
        .finish_sheet(Some(&StreamSheetFooter::default()))
        .unwrap();
    assert_eq!(wstats.rows_written, 25);
    assert_eq!(wstats.cells_written, 50);

    let mut reader =
        StreamingSheetReader::new(xml_buf.as_slice(), None, StreamingSaxLimits::default());
    let mut count = 0usize;
    let mut rows = 0usize;
    reader
        .for_each_chunk(10, |chunk| {
            rows += chunk.len();
            for row in chunk {
                count += row.cells.len();
            }
            Ok(())
        })
        .expect("stream-read chunks");
    assert_eq!(rows, 25);
    assert_eq!(count, 50);
}

#[test]
fn streaming_sax_enforces_max_cells_budget_fail_closed() {
    let mut xml_buf = Vec::new();
    let mut writer = StreamingSheetWriter::new_inline(&mut xml_buf);
    writer.begin_sheet(&StreamSheetMetadata::default()).unwrap();
    for r in 1..=20u32 {
        writer
            .write_row(&StreamRow {
                row_index: r,
                height: None,
                custom_height: false,
                hidden: false,
                outline_level: 0,
                cells: vec![StreamCell {
                    addr: CellAddr::new(r, 1).unwrap(),
                    style: StyleId(0),
                    value: CellValue::Number(r as f64),
                    formula: None,
                    raw_sst_index: None,
                }],
            })
            .unwrap();
    }
    writer
        .finish_sheet(Some(&StreamSheetFooter::default()))
        .unwrap();

    let tight = StreamingSaxLimits {
        max_cells: 10,
        ..StreamingSaxLimits::default()
    };
    let mut reader = StreamingSheetReader::new(xml_buf.as_slice(), None, tight);
    assert!(reader.for_each_chunk(5, |_| Ok(())).is_err());
}

#[test]
fn hyperlinks_single_cell_and_range_roundtrip() {
    let links = vec![
        HyperlinkSpec {
            range: CellRect::from_a1_range("A22").unwrap(),
            target: HyperlinkTarget::ExternalUrl("https://github.com/AquilaXk/xlsx6".into()),
            location_fragment: None,
            display: Some("xlsx6".into()),
            tooltip: Some("Repo".into()),
            uid: None,
        },
        HyperlinkSpec {
            range: CellRect::from_a1_range("B1:B2").unwrap(),
            target: HyperlinkTarget::InternalLocation("Sheet2!A1".into()),
            location_fragment: None,
            display: None,
            tooltip: None,
            uid: None,
        },
    ];
    let (rids, rels_opt) = prepare_worksheet_hyperlink_rids(&links, None);
    let mut ws_xml = String::from("<worksheet>");
    write_worksheet_hyperlinks_xml(&mut ws_xml, &links, &rids);
    ws_xml.push_str("</worksheet>");

    let parsed = parse_worksheet_hyperlinks(&ws_xml, rels_opt.as_deref());
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].range, CellRect::from_a1_range("A22").unwrap());
    assert_eq!(
        parsed[0].target,
        HyperlinkTarget::ExternalUrl("https://github.com/AquilaXk/xlsx6".into())
    );
    assert_eq!(
        parsed[1].target,
        HyperlinkTarget::InternalLocation("Sheet2!A1".into())
    );
}

#[test]
fn swar_lexer_byte_and_xml_scanners() {
    let hay = b"alpha<beta>gamma&delta\"eps'zeta\r\n";
    assert_eq!(find_byte_swar(hay, b'<'), Some(5));
    assert_eq!(find_xml_lt_swar(hay, 0), Some(5));
    assert_eq!(find_xml_special_swar(hay, 0), Some(5));
    assert_eq!(find_xml_tag_end_swar(hay, 5), Some(10));
    assert_eq!(find_any_2_swar(hay, b'>', b'&'), Some(10));
    assert_eq!(find_any_3_swar(hay, b'"', b'\'', b'&'), Some(16));
    assert_eq!(find_any_4_swar(hay, b'z', b'"', b'\'', b'&'), Some(16));
    assert_eq!(count_byte_swar(b"a,b,c,d,e,f,g,h,i,j", b','), 9);
    assert!(is_all_ascii_swar(hay));
    assert!(!is_all_ascii_swar("한글".as_bytes()));
    assert_eq!(
        scan_xml_for_bang_swar(b"<root><!--hi--></root>", 0),
        Some(6)
    );
}

#[test]
fn swar_csv_parser_handles_quotes_and_crlf() {
    let recs = parse_csv_records_swar("a,\"b,c\",d\r\n1,\"2\"\"3\",4\r\n", b',');
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0], vec!["a", "b,c", "d"]);
    assert_eq!(recs[1], vec!["1", "2\"3", "4"]);
}

#[test]
fn structural_compare_xlsx_bytes_detects_identical_and_changed_cells() {
    let mut sh1 = minimal_sheet();
    let bytes1 = encode_simple(&[sh1.clone()]);
    let rep_same = compare_xlsx_bytes(&bytes1, &bytes1, &DiffOptions::default()).unwrap();
    assert!(rep_same.is_identical());

    sh1.set_cell(
        CellAddr::from_a1("B1").unwrap(),
        StoredCell {
            raw_formula: None,
            value: CellValue::Number(99.0),
            style: StyleId(0),
            is_spill_ghost: false,
        },
    );
    let bytes2 = encode_simple(&[sh1]);
    let rep_diff = compare_xlsx_bytes(&bytes1, &bytes2, &DiffOptions::default()).unwrap();
    assert!(!rep_diff.is_identical());
    assert!(!rep_diff.mismatches.is_empty());
}

#[test]
fn poi_xltx_template_decodes_cleanly() {
    let xltx_bytes = fs::read(
        repo_root().join("tests/fixtures/external/apache-poi/test-data/spreadsheet/test.xltx"),
    )
    .expect("test.xltx exists");
    let pkg = decode_xlsx(&xltx_bytes).expect("test.xltx template must decode cleanly");
    assert!(!pkg.sheets.is_empty());
}

#[test]
fn poi_xmlbomb_security_fixtures_fail_closed() {
    for rel in [
        "tests/fixtures/external/apache-poi/test-data/spreadsheet/poc-xmlbomb.xlsx",
        "tests/fixtures/external/apache-poi/test-data/spreadsheet/poc-xmlbomb-empty.xlsx",
        "tests/fixtures/external/apache-poi/test-data/spreadsheet/poc-shared-strings.xlsx",
    ] {
        let bytes = fs::read(repo_root().join(rel)).expect("security fixture exists");
        assert!(
            decode_xlsx(&bytes).is_err(),
            "{rel} must fail closed during OOXML decode"
        );
    }
}

#[test]
fn poi_encrypted_ole2_xlsx_fails_closed() {
    let enc_bytes =
        fs::read(repo_root().join(
            "tests/fixtures/external/apache-poi/test-data/spreadsheet/protected_passtika.xlsx",
        ))
        .expect("protected_passtika.xlsx exists");
    assert!(
        matches!(
            decode_xlsx(&enc_bytes),
            Err(OoxmlError::EncryptedOle2Container)
        ),
        "protected_passtika.xlsx must fail closed as EncryptedOle2Container"
    );
}

#[test]
fn poi_legacy_biff8_xls_rejected_fail_closed_by_ooxml_decoder() {
    let xls_bytes = fs::read(
        repo_root().join("tests/fixtures/external/apache-poi/test-data/spreadsheet/SampleSS.xls"),
    )
    .expect("SampleSS.xls exists");
    assert!(
        matches!(
            decode_xlsx(&xls_bytes),
            Err(OoxmlError::LegacyBiffXlsContainer | OoxmlError::EncryptedOle2Container)
        ),
        "SampleSS.xls must fail closed as an OLE2/BIFF container in OOXML decoder"
    );
}
