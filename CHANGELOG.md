# Changelog

All notable changes to `xlsx6` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-25

### Added
- **9-crate zero-dependency pure-Rust workspace**:
  - `xlsx6-grid`: 3-level 64-bit sparse bitboards (`HierBitTree64`), `HierColZoneMap`, 2D STR R-Tree spatial index, `EpochCacheStore`, delta-varint undo journal, ECMA-376 number/date formatter, conditional formatting, AutoFilter, and locale collation.
  - `xlsx6-formula`: 508 synchronized spreadsheet functions across 6 locales (`en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`), Dynamic Arrays & `#SPILL!`, 64-bit packed bytecode VM, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer`, matrix/SVD/`GROUPBY`/`PIVOTBY`, statistical, financial, time-series, and symbolic algebra engines.
  - `xlsx6-ooxml`: Fail-Closed ZIP64 + bounded DEFLATE, 64-bit SWAR XML/CSV lexer, streaming SAX reader/writer, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, AES-CBC), DrawingML color transforms, and bidirectional PivotTable/Chart OOXML codecs.
  - `xlsx6-edit`: Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder`, Undo/Redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, GoalSeek, 3-way semantic diff/merge, and collaborative CRDT operations.
  - `xlsx6-formats`: BIFF8 `.xls` RPN codec & OLE2 writer, OpenDocument `.ods` & OpenFormula codec, RFC 4180 / CP949 CSV codec, HTML5/GFM/LaTeX/SQL exporters, LP/MILP/L-BFGS-B solver, ETL, OLAP cube, ETS/Monte Carlo, and dense linear algebra/FFT.
  - `xlsx6-render`: Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer, BiDi/UAX #14 shaping, pure-Rust baseline & progressive JPEG decoder, anti-aliased vector canvas & chart renderer, print pagination, and TrueType `/FontFile2` subset PDF 1.7 exporter.
  - `xlsx6`: Unified public facade crate with `Send + Sync` API tests, AST-aware property tests + structured mutation fuzzer, 1,135-fixture Fail-Closed differential suite, and pure-Rust benchmarks.
  - `xlsx6-cli`: Standalone zero-dependency CLI (`eval`, `inspect`, `render`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) with direct end-to-end integration tests.
  - `xlsx6-wasm` & `@aquilaxk/xlsx6-wasm`: Pure-Rust `wasm32-unknown-unknown` `cdylib` (`0` imports, `22` exports), deterministic `--remap-path-prefix` builds with Fail-Closed SHA-256 `PROVENANCE.json`, 19/19 host office shell MessagePort embed RPCs, `host-fonts-v1`, React/Vue/Web Component/WebGPU adapters, and 100% 0-LSB Native CLI == WASM render parity.
- **DevSecOps & Release Automation**:
  - CI pipeline with hygiene audit, `rustfmt`, strict `clippy`, strict `rustdoc`, MSRV (`1.80.0`) check, multi-OS tests, deterministic WASM provenance verification, self-contained visual & determinism gate, benchmark summary, and SonarCloud LCOV coverage integration.
  - Security workflow with pinned Trivy (vuln/secret/misconfig) and Semgrep SAST SARIF scans.
  - Regression workflow with 1,135-fixture SHA-256 manifest verification, benchmarks, headless reference recalculation oracle, and enforced visual parity gates.
  - Tag-triggered Release CD producing 4-target native CLI archives, WASM bundle + standalone `.wasm`, CycloneDX 1.5 SBOM, `SHA256SUMS.txt`, GitHub Release assets, and OIDC-provenance npm publication.
- **Community & Governance Files**:
  - Added `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, `.editorconfig`, `.gitattributes`, and `.github/PULL_REQUEST_TEMPLATE.md`.
