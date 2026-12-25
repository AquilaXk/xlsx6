# Third-Party Notices

`xlsx6` workspace crates (`xlsx6-grid`, `xlsx6-formula`, `xlsx6-ooxml`, `xlsx6-edit`, `xlsx6-formats`, `xlsx6-render`, `xlsx6`, `xlsx6-cli`, `xlsx6-wasm`) have **zero** third-party Rust crate dependencies and are original pure-Rust implementations dual-licensed under `MIT OR Apache-2.0`.

## Bundled Open-Source TrueType Fonts (`assets/fonts/`)

To guarantee zero-install, metric-compatible TrueType rendering across Linux, macOS, Windows, and WebAssembly test harnesses, `assets/fonts/` bundles the open-source Carlito font family (metric-compatible with Calibri):

- **Font Family**: Carlito (`Carlito-Regular.ttf`, `Carlito-Bold.ttf`, `Carlito-Italic.ttf`, `Carlito-BoldItalic.ttf`)
- **Copyright**: Copyright (c) 2013 Google Corporation
- **License**: SIL Open Font License, Version 1.1 (`OFL-1.1`)
- **Full License Text**: [`assets/fonts/OFL-Carlito.txt`](assets/fonts/OFL-Carlito.txt)

## External Spreadsheet Test Fixtures (`tests/fixtures/external/`)

To verify real-world OOXML (`.xlsx`/`.xlsm`/`.xltx`), BIFF8 (`.xls`), OpenDocument (`.ods`), and CSV (`.csv`) interoperability and formula recalculation parity, `tests/fixtures/external/` includes 1,154 permissive-licensed test workbooks and tables (701 `.xlsx`, 14 `.xlsm`, 419 `.xls`, 1 `.xltx`, 12 `.ods`, 7 `.csv`) from the following open-source projects. Every file's exact size, SHA-256 hash, upstream path, license, and pinned `upstream_commit` SHA is recorded in `tests/fixtures/external/MANIFEST.sha256.tsv` and enforced by `scripts/hygiene_audit.py`, `.github/workflows/regression.yml`, and `cargo test`.

### 1. IronCalc Test Fixtures (`tests/fixtures/external/ironcalc/`)
- **Project**: IronCalc (`https://github.com/ironcalc/IronCalc`)
- **Pinned Upstream Commit**: `119aada6d72f81a0412032816835578c17e5cd83`
- **License**: Dual-licensed under MIT License or Apache License, Version 2.0 (`MIT OR Apache-2.0`)
- **Scope**: 336 `.xlsx` test workbooks (`bindings/nodejs/` and `xlsx/tests/`, 336/336 upstream `.xlsx` fixtures; `bindings/nodejs/example.xlsx` is byte-identical upstream to `xlsx/tests/example.xlsx`) used strictly as black-box spreadsheet input fixtures for parsing, formula evaluation parity against cached `<v>` values, and OOXML roundtrip verification. No source code from IronCalc is copied or linked.

### 2. Excelize Test Fixtures (`tests/fixtures/external/excelize/`)
- **Project**: Excelize (`https://github.com/qax-os/excelize`)
- **Pinned Upstream Commit**: `fbd656348565e02058e9bcebf15afcabe73b44c1`
- **License**: BSD 3-Clause License (`BSD-3-Clause`)
- **Scope**: 9 `.xlsx` test workbooks (`test/`) used strictly as black-box spreadsheet input fixtures for parsing, encryption/OLE2 classification, formula evaluation, and roundtrip verification. No source code from Excelize is copied or linked.

### 3. Univer Test Fixtures (`tests/fixtures/external/univer/`)
- **Project**: Univer (`https://github.com/dream-num/univer`)
- **Pinned Upstream Commit**: `558df18cd62af33dd73a14d2f2e947651b2b2646`
- **License**: Apache License, Version 2.0 (`Apache-2.0`)
- **Scope**: 2 `.xlsx` test workbooks (`packages/sheets-ui/src/services/clipboard/__tests__/assets/xlsx/`, 2/2 upstream `.xlsx` fixtures) used strictly as black-box spreadsheet input fixtures for OOXML parsing, formula evaluation, and roundtrip verification. No source code from Univer is copied or linked.

### 4. Apache POI Test Fixtures (`tests/fixtures/external/apache-poi/`)
- **Project**: Apache POI (`https://github.com/apache/poi`)
- **Pinned Upstream Commit**: `ae74620de8a8`
- **License**: Apache License, Version 2.0 (`Apache-2.0`)
- **Scope**: 788 test workbooks (354 `.xlsx`, 14 `.xlsm`, 419 `.xls`, 1 `.xltx` — all 788/788 upstream `.xlsx`/`.xlsm`/`.xls`/`.xltx` fixtures from `test-data/spreadsheet/` at commit `ae74620de8a8`), used strictly as black-box spreadsheet input fixtures for OOXML/BIFF8 parsing, macro-enabled workbook and template handling, security/malformed-container Fail-Closed checks, chart/header/footer/style inspection, formula evaluation, and roundtrip verification. No source code from Apache POI is copied or linked.

### 5. Calamine OpenDocument Test Fixtures (`tests/fixtures/external/calamine/`)
- **Project**: Calamine (`https://github.com/tafia/calamine`)
- **Pinned Upstream Commit**: `9022e357094bf006bb6f66ea040ba362c52c95ce`
- **License**: MIT License (`MIT`)
- **Scope**: 12 `.ods` OpenDocument Spreadsheet fixtures (`tests/`) covering multi-sheet workbooks, merged/covered cells, date/time values, repeated rows, whitespace handling, cached errors, and DoS protection, used strictly as black-box `.ods` decoding and roundtrip test inputs. No source code from Calamine is copied or linked.

### 6. BurntSushi rust-csv Test Fixtures (`tests/fixtures/external/rust-csv/`)
- **Project**: rust-csv (`https://github.com/BurntSushi/rust-csv`)
- **Pinned Upstream Commit**: `05612e87e6e92910d40d7214b70952b8434fef9b`
- **License**: MIT License (`MIT`)
- **Scope**: 7 `.csv` fixtures (`examples/data/`) covering standard RFC 4180 CSV, headerless rows, colon delimiters, Latin-1 encoding, embedded NULs, and quoted/multiline edge cases, used strictly as black-box `.csv` decoding and roundtrip test inputs. No source code from rust-csv is copied or linked.

## System Fonts Used at Runtime / Visual Verification

In addition to bundled Carlito (`OFL-1.1`), `xlsx6`'s pure-Rust TrueType/SFNT renderer can load system-installed fonts at runtime (or caller-provided font byte slices) and does not redistribute proprietary font binaries. Visual parity verification against LibreOffice Calc uses open-source metric-compatible fonts including Carlito (`OFL-1.1`) and Liberation Sans (`OFL-1.1`).
