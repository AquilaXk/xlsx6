# Third-Party Notices

`xlsx6` workspace crates (`xlsx6-grid`, `xlsx6-formula`, `xlsx6-ooxml`, `xlsx6-edit`, `xlsx6-formats`, `xlsx6-render`, `xlsx6`, `xlsx6-cli`, `xlsx6-wasm`) have **zero** third-party Rust crate dependencies and are original clean-room implementations dual-licensed under `MIT OR Apache-2.0`.

## External Spreadsheet Test Fixtures (`tests/fixtures/external/`)

To verify real-world OOXML (`.xlsx`/`.xlsm`/`.xltx`) and BIFF8 (`.xls`) interoperability and formula recalculation parity, `tests/fixtures/external/` includes 1,135 permissive-licensed test workbooks (1,128 unique SHA-256 digests: 701 `.xlsx`, 14 `.xlsm`, 419 `.xls`, 1 `.xltx`) from the following open-source projects. Every file's exact size, SHA-256 hash, upstream path, and license is recorded in `tests/fixtures/external/MANIFEST.sha256.tsv` and enforced by `scripts/cleanroom_audit.py` and `cargo test`.

### 1. IronCalc Test Fixtures (`tests/fixtures/external/ironcalc/`)
- **Project**: IronCalc (`https://github.com/ironcalc/IronCalc`)
- **License**: Dual-licensed under MIT License or Apache License, Version 2.0 (`MIT OR Apache-2.0`)
- **Scope**: 336 `.xlsx` test workbooks (`bindings/nodejs/` and `xlsx/tests/`, 336/336 upstream `.xlsx` fixtures; `bindings/nodejs/example.xlsx` is byte-identical upstream to `xlsx/tests/example.xlsx`) used strictly as black-box spreadsheet input fixtures for parsing, formula evaluation parity against Excel-cached `<v>` values, and OOXML roundtrip verification. No source code from IronCalc is copied or linked.

### 2. Excelize Test Fixtures (`tests/fixtures/external/excelize/`)
- **Project**: Excelize (`https://github.com/qax-os/excelize`)
- **License**: BSD 3-Clause License (`BSD-3-Clause`)
- **Scope**: 9 `.xlsx` test workbooks (`test/`) used strictly as black-box spreadsheet input fixtures for parsing, encryption/OLE2 classification, formula evaluation, and roundtrip verification. No source code from Excelize is copied or linked.

### 3. Univer Test Fixtures (`tests/fixtures/external/univer/`)
- **Project**: Univer (`https://github.com/dream-num/univer`)
- **License**: Apache License, Version 2.0 (`Apache-2.0`)
- **Scope**: 2 `.xlsx` test workbooks (`packages/sheets-ui/src/services/clipboard/__tests__/assets/xlsx/`, 2/2 upstream `.xlsx` fixtures) used strictly as black-box spreadsheet input fixtures for OOXML parsing, formula evaluation, and roundtrip verification. No source code from Univer is copied or linked.

### 4. Apache POI Test Fixtures (`tests/fixtures/external/apache-poi/`)
- **Project**: Apache POI (`https://github.com/apache/poi`)
- **License**: Apache License, Version 2.0 (`Apache-2.0`)
- **Scope**: 788 test workbooks (354 `.xlsx`, 14 `.xlsm`, 419 `.xls`, 1 `.xltx` — all 788/788 upstream `.xlsx`/`.xlsm`/`.xls`/`.xltx` fixtures from `test-data/spreadsheet/` at commit `ae74620de8a8`), used strictly as black-box spreadsheet input fixtures for OOXML/BIFF8 parsing, macro-enabled workbook and template handling, security/malformed-container Fail-Closed checks, chart/header/footer/style inspection, formula evaluation, and roundtrip verification. No source code from Apache POI is copied or linked.

## System Fonts Used at Runtime / Visual Verification

`xlsx6`'s pure-Rust TrueType/SFNT renderer loads system-installed fonts at runtime (or caller-provided font byte slices) and does not redistribute proprietary font binaries. Visual parity verification against LibreOffice Calc uses system/LibreOffice-bundled open-source fonts such as Liberation Sans (SIL Open Font License 1.1) and Carlito (SIL Open Font License 1.1).
