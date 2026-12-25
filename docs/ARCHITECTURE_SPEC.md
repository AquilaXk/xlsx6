# xlsx6 Architecture Specification

`xlsx6` is an original, spec-compliant, zero-external-dependency pure-Rust spreadsheet calculation, editing, multi-format codec, and TrueType rendering engine targeting native binaries and WebAssembly (`wasm32-unknown-unknown`).

## 1. Layered Workspace Architecture

All 9 workspace crates follow strict downward dependency boundaries with zero circular edges and zero third-party Cargo crates (`Cargo.lock` contains only workspace members):

| Layer | Crate | Responsibilities |
| :--- | :--- | :--- |
| 1 | `xlsx6-grid` | 3-level 64-bit sparse bitboards (`HierBitTree64`), `HierColZoneMap`, 2D STR R-Tree spatial index, `EpochCacheStore`, delta-varint `SheetUndoJournal`, ECMA-376 number/date formatters, conditional formatting, AutoFilter, locale collation |
| 2 | `xlsx6-formula` | Pratt parser, 508 synchronized functions across 6 locales (`en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`), Dynamic Arrays (`#SPILL!`), 64-bit packed bytecode VM, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer`, matrix/SVD/statistical/financial/time-series/symbolic engines |
| 3 | `xlsx6-ooxml` | Fail-Closed ZIP64 + bounded DEFLATE, 64-bit SWAR XML/CSV lexer, low-memory streaming SAX reader/writer, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-CBC), DrawingML colors, bidirectional PivotTable/Chart OOXML codecs, unknown-part passthrough |
| 4 | `xlsx6-edit` | Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder` SDK, invertible undo/redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, GoalSeek, 3-way semantic diff/merge, collaborative CRDT ops |
| 5 | `xlsx6-formats` | Legacy BIFF8 `.xls` RPN codec & OLE2 writer, OpenDocument `.ods` & OpenFormula, RFC 4180 & CP949 CSV, HTML5/GFM/LaTeX/SQL exporters, Two-Phase Simplex LP/MILP/L-BFGS-B solver, PowerQuery M ETL, OLAP cubes, ETS/Monte Carlo, dense linear algebra |
| 6 | `xlsx6-render` | Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer, BiDi/UAX #14/Kinsoku shaping, baseline & progressive (`SOF0`/`SOF2`) JPEG decoder, vector charts & sparklines, print pagination & tiling, SVG export, TrueType `/FontFile2` subset PDF 1.7 exporter |
| 7 | `xlsx6` | Unified public facade crate re-exporting workspace APIs, doctests, property/fuzz tests, 1,135-fixture corpus suite, and benchmarks |
| 8 | `xlsx6-cli` | Standalone CLI binary (`init-sample`, `validate`, `eval`, `inspect`, `render`, `export-svg`, `render-diff`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) |
| 9 | `xlsx6-wasm` | Deterministic `wasm32-unknown-unknown` `cdylib` (`0` imports, `64 MiB` staging buffers, multi-session handles, zero-copy RGBA8 framebuffers, `host-fonts-v1`, 19/19 embed RPCs) |

## 2. Engineering & Security Invariants

1. **Zero `unsafe` code**: Every crate target enforces `#![forbid(unsafe_code)]` (`xlsx6-wasm` uses `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` strictly for `wasm32` `#[no_mangle]` C-ABI exports with `0` `unsafe` blocks).
2. **Zero external Cargo dependencies**: All codecs, cryptography, math kernels, SFNT parsers, JPEG decoders, and PDF writers are implemented in pure Rust (`std` only).
3. **Fail-Closed untrusted input bounds**:
   - ZIP64/DEFLATE: `128 MiB` per entry, `512 MiB` per archive, `200:1` compression ratio cap, path-traversal and duplicate-entry rejection.
   - XML: strict nesting depth limits and `<!DOCTYPE` / `<!ENTITY` XXE blocking.
   - WASM: `64 MiB` binary/JSON staging cap and `32 MiB` single font buffer cap.
4. **Cross-OS font independence**: `FontRegistry::load_system_defaults()` discovers `XLSX6_FONT_DIR`, bundled OFL 1.1 `assets/fonts/Carlito-*.ttf`, and OS system directories (Linux, macOS, Windows `C:\Windows\Fonts`).
5. **Web Studio layout**: The private local WebAssembly Studio (`xlsx6-web-demo`, `"private": true`) lives in `web-demo/` (retained for backward compatibility with existing scripts, `PROVENANCE.json`, and GitHub Release WASM bundles) and exposes 9 pure-ESM/asset module exports.

## 3. Automated Quality Gates

Every change is verified by:
1. `python3 scripts/hygiene_audit.py`: Enforces 0 external Cargo deps, 0 `unsafe` blocks, 0 non-test `.unwrap()`, 0 legacy `mod.rs`, SHA-256 fixture provenance, and neutral specification terminology.
2. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`.
3. `cargo test --workspace --all-targets --locked` and `cargo test --workspace --doc --locked` across Linux, macOS, and Windows.
4. Self-contained CLI visual roundtrip (`render-diff --threshold 2.0`), SVG export, `validate`, and byte-identical PDF `cmp -s` determinism gate.
5. `npm run verify:provenance`, fresh Linux WASM build + `npm test` (including `100.000%` 0-LSB Native CLI == WASM parity), CSP dev-server self-check, and standalone ESM import smoke across all 9 local module exports.
6. Headless reference differential oracle (`scripts/oracle_verify.py`) and 30-page visual parity regression suite (`scripts/visual_parity_calc.py`).
