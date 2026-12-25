# Third-Party Notices

`xlsx6` production engine crates (`xlsx6-grid`, `xlsx6-formula`, `xlsx6-ooxml`, `xlsx6-edit`) have **zero** third-party Rust crate dependencies and are original clean-room implementations dual-licensed under `MIT OR Apache-2.0`.

## External Spreadsheet Test Fixtures (`tests/fixtures/external/`)

To verify real-world OOXML (`.xlsx`) and BIFF8 (`.xls`) interoperability and formula recalculation parity, `tests/fixtures/external/` includes permissive-licensed test workbooks from the following open-source projects. Every file's exact size, SHA-256 hash, upstream path, and license is recorded in `tests/fixtures/external/MANIFEST.sha256.tsv` and enforced by `scripts/cleanroom_audit.py` and `cargo test`.

### 1. IronCalc Test Fixtures (`tests/fixtures/external/ironcalc/`)
- **Project**: IronCalc (`https://github.com/ironcalc/IronCalc`)
- **License**: Dual-licensed under MIT License or Apache License, Version 2.0 (`MIT OR Apache-2.0`)
- **Scope**: 335 `.xlsx` test workbooks (`base/tests/` and `xlsx/tests/`) used strictly as black-box spreadsheet input fixtures for parsing, formula evaluation parity against Excel-cached `<v>` values, and OOXML roundtrip verification. No source code from IronCalc is copied or linked.

### 2. Excelize Test Fixtures (`tests/fixtures/external/excelize/`)
- **Project**: Excelize (`https://github.com/qax-os/excelize`)
- **License**: BSD 3-Clause License (`BSD-3-Clause`)
- **Scope**: 9 `.xlsx`/`.xlsm` test workbooks (`test/`) used strictly as black-box spreadsheet input fixtures for parsing, encryption/OLE2 classification, formula evaluation, and roundtrip verification. No source code from Excelize is copied or linked.

### 3. Apache POI Test Fixtures (`tests/fixtures/external/apache-poi/`)
- **Project**: Apache POI (`https://github.com/apache/poi`)
- **License**: Apache License, Version 2.0 (`Apache-2.0`)
- **Scope**: 60 `.xlsx` and `.xls` test workbooks (`test-data/spreadsheet/`) used strictly as black-box spreadsheet input fixtures for OOXML/BIFF8 parsing, chart/header/footer/style inspection, formula evaluation, and roundtrip verification. No source code from Apache POI is copied or linked.

## System Fonts Used at Runtime / Visual Verification

`xlsx6`'s pure-Rust TrueType/SFNT renderer loads system-installed fonts at runtime (or caller-provided font byte slices) and does not redistribute proprietary font binaries. Visual parity verification against LibreOffice Calc uses system/LibreOffice-bundled open-source fonts such as Liberation Sans (SIL Open Font License 1.1) and Carlito (SIL Open Font License 1.1).
