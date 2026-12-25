# xlsx6 — Clean-Room Pure-Rust Spreadsheet Core Engine

`xlsx6` is a zero-dependency, `#![forbid(unsafe_code)]` pure-Rust spreadsheet calculation, editing, OOXML/BIFF8/ODS/CSV/PDF I/O, TrueType rendering, and analytics engine targeting native binaries and `wasm32-unknown-unknown` (`@xlsx6/studio`).

## 8-Crate Layered Workspace Architecture

Every pure-Rust crate enforces `#![forbid(unsafe_code)]` (`xlsx6-wasm` enforces `#[cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` with `0` `unsafe` blocks), `0` external Cargo dependencies (`Cargo.lock` contains only the 8 workspace crates), `0` legacy `mod.rs` files, `0` source files above `1,500` LOC (max `1,419` LOC), `Display + std::error::Error` on 100% of public error types, `#[non_exhaustive]` on extensible public enums, and `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` exit `0`.

| Crate | `src/` Files | `src/` LOC | Test/Bench LOC | Primary Responsibilities |
|---|---:|---:|---:|---|
| `xlsx6-grid` | `51` | `24,357` | `1,628` | `HierBitTree64` 3-level 64-bit sparse bitboards, `HierColZoneMap`, 2D STR R-Tree `RectSpatialIndex`, `EpochCacheStore`, delta-varint `SheetUndoJournal`, ECMA-376 number/date formatter, conditional formatting, AutoFilter, Unicode/CJK/Hangul/DIN 5007 `locale_collation` |
| `xlsx6-formula` | `75` | `55,116` | `3,249` | 508 synchronized spreadsheet functions (6 locales: `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`), Dynamic Arrays & `#SPILL!`, 64-bit packed `PackedOp` bytecode VM + `DirtyBitboardPropagator`, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer` (`CostModel` + `EXPLAIN`), `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, `statistical_engine`, `financial_engine`, `timeseries_engine` (ARIMA/STL/Kalman/HP/GARCH/FFT), `symbolic_algebra`, rich span diagnostics |
| `xlsx6-ooxml` | `31` | `17,398` | `603` | Fail-Closed ZIP64 + bounded DEFLATE (`128 MiB`/`512 MiB`/`200:1`), 64-bit SWAR XML/CSV lexer (`swar_lexer`), low-memory `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML `color_transform`, bidirectional `pivot_ooxml` & `chart_ooxml` |
| `xlsx6-edit` | `68` | `49,325` | `14,238` | Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder` DX SDK, Undo/Redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, BIFF8 `.xls` RPN codec & OLE2 writer, styled OpenFormula `.ods` codec, Two-Phase Simplex LP / MILP / L-BFGS-B solver, Power Query M expressions, LCS 3-way semantic diff/merge, HTML5/GFM/LaTeX/SQL exporters |
| `xlsx6-render` | `16` | `12,311` | `0` | Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer (`ttf_engine`), BiDi/UAX #14/Kinsoku shaping (`ttf_shaping`), AA `vector_canvas`, `ooxml_drawing_io` & `chart_renderer`, horizontal/vertical print pagination & tiling (`sheet_renderer`), embedded TrueType `/FontFile2` subset PDF 1.7 exporter (`pdf_subset`, `pdf_export`), `WorkbookRenderExt` |
| `xlsx6` | `1` | `58` | `4,785` | Ergonomic public facade crate re-exporting core workspace types, `Send + Sync` API tests, deterministic shrinking property tests + structured mutation fuzzer (`proptest_and_fuzz.rs`), 777-fixture differential suite, and pure-Rust `benches/engine_benchmarks.rs` |
| `xlsx6-cli` | `1` | `582` | `0` | Standalone `xlsx6` CLI binary (`eval`, `inspect`, `render`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) |
| `xlsx6-wasm` | `3` | `1,813` | `84` | Pure-Rust `cdylib` + `rlib` WASM engine (`wasm32-unknown-unknown`, `0` imports, `22` exports): 64 MiB dynamic staging buffers, multi-session handles, zero-copy RGBA8 TrueType rendering, `host-fonts-v1` font registration (`xlsx6_register_font_bytes`), and ConsorsOffice embed commands |
| **Workspace Total** | **`246` (`288` incl. tests/benches)** | **`160,960`** | **`24,587`** | **`0` external Cargo dependencies; max `src/` file `1,419` LOC; `0` `unsafe` blocks; `0` prod `.unwrap()`** |

### Hard Guarantees (Enforced in CI & `scripts/cleanroom_audit.py`)
- **Zero external Cargo dependencies**: `Cargo.lock` contains workspace crates only (`0` third-party crates; enforced via `deny.toml` and `cleanroom_audit.py`).
- **100% safe Rust**: `0` `unsafe` blocks across all 288 Rust files, `0` non-test `.unwrap()` or `todo!()` calls, `0` legacy `mod.rs` files.
- **Zero warnings**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`, and `cargo check --workspace --target wasm32-unknown-unknown --locked`.
- **Fail-Closed security**: ZIP bomb/ratio ceilings, path-traversal & duplicate-entry rejection, XML depth caps, and `<!DOCTYPE`/`<!ENTITY` XXE blocking across OOXML, ODS, and streaming SAX paths.
- **License**: `MIT OR Apache-2.0` (see [`LICENSE`](LICENSE) and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)).

## External Permissive Corpus & Differential Verification (`777` Fixtures)

`tests/fixtures/external/` vendors **777 real-world `.xlsx`/`.xlsm`/`.xls` workbooks** (`776` unique SHA-256 digests) under permissive licenses verified by SHA-256 and byte length in [`tests/fixtures/external/MANIFEST.sha256.tsv`](tests/fixtures/external/MANIFEST.sha256.tsv):

- **IronCalc** (`MIT OR Apache-2.0`): `336 / 336` `.xlsx`
- **Excelize** (`BSD-3-Clause`): `9 / 9` `.xlsx`
- **Univer** (`Apache-2.0`): `2 / 2` `.xlsx`
- **Apache POI** (`Apache-2.0`): `430` (`301` `.xlsx`, `14 / 14` `.xlsm`, `115` `.xls`)

`crates/xlsx6/tests/external_corpus_differential.rs` accounts for **every single fixture (`777 / 777`) Fail-Closed with zero silent skips**:
- **`651 / 651`** valid `.xlsx`/`.xlsm` decoded, recalculated, and save-to-reload roundtripped cleanly.
- **`115 / 115`** legacy BIFF8 `.xls` containers decoded cleanly.
- **`8 / 8`** intentionally malformed / XXE (`CVE-2014-3529`) / duplicate-ZIP / row-overflow DoS fixtures rejected Fail-Closed.
- **`3 / 3`** OLE2 MS-OFFCRYPTO encrypted containers rejected Fail-Closed in the unauthenticated OOXML decoder.
- **Non-volatile formula differential parity**: **`118,809 / 118,809` (`100.000%`)** evaluated formulas match cached spreadsheet values with **`0` unexpected `#NAME?` errors** (with volatile `NOW()`/`TODAY()`/`RAND*()` excluded; CLI `verify-corpus` reports `118,763 / 118,849 = 99.93%` including volatile functions and `3` VBA UDF calls in `testNames.xlsm`).
- **Headless LibreOffice Calc oracle (`scripts/oracle_verify.py`)**: strips all cached `<v>` values, recalculates fresh in headless LibreOffice Calc, and verifies **`65 / 65`** formula cells match (`max numeric delta = 9.004e-11`).

## TrueType Vector Rendering, PDF 1.7 & Honest Visual Parity vs LibreOffice Calc

`xlsx6-render` renders worksheets directly to anti-aliased RGBA/PNG and embedded TrueType `/FontFile2` subset PDF 1.7 using its own pure-Rust SFNT parser, 8x vertical supersampled analytic scanline rasterizer, Normal-font MDW column-width calibration, horizontal & vertical print-page tiling, shared border conflict resolution, conditional formatting DataBars/IconSets, sparklines, and embedded OOXML charts (with titles, legends, Y-axis ticks/gridlines, X-axis categories, and data labels).

Honest external visual parity measured by zero-pip [`scripts/visual_parity_calc.py`](scripts/visual_parity_calc.py) against headless LibreOffice Calc (`soffice --headless --calc --convert-to pdf` + `pdftoppm -r 96`) across **10 multi-source workbooks (30 pages)** with `--strict-pages --min-ssim 0.85 --min-w16 92.0 --min-fg-w16 32.0 --min-fg-w16-1px 62.0`:

- **Aggregate (10 workbooks, 30 pages, `pages_match = 10/10`)**:
  - Whole page: `exact = 92.70%`, `within16 = 94.65%`, `SSIM = 0.8941`, `MAE = 4.32`
  - Foreground-only (non-white union): `FG exact = 25.72%`, `FG within16 = 35.95%`, `FG +/-1px within16 = 67.67%`, `FG MAE = 57.57`

| Workbook / Page | Pages (LO vs xlsx6) | Whole `exact` | Whole `w16` | Whole MAE | SSIM | FG Area | FG `exact` | FG `w16` | FG `+/-1px` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `phase4_dx.xlsx` P1 | `3 vs 3` | `92.21%` | `93.58%` | `6.83` | `0.8544` | `26.1%` | `70.39%` | `75.41%` | `91.76%` |
| `phase4_dx.xlsx` P2 | `3 vs 3` | `97.06%` | `97.67%` | `2.51` | `0.9590` | `7.2%` | `59.87%` | `67.78%` | `89.46%` |
| `phase4_dx.xlsx` P3 | `3 vs 3` | `93.73%` | `95.14%` | `4.98` | `0.8860` | `19.4%` | `68.03%` | `75.00%` | `91.40%` |
| `Book1.xlsx` P1 (Monitor + Brand) | `5 vs 5` | `73.83%` | `85.75%` | `9.08` | `0.9126` | `31.3%` | `16.44%` | `54.47%` | `57.28%` |
| `Book1.xlsx` P2 (Brand Chart) | `5 vs 5` | `84.60%` | `87.64%` | `6.01` | `0.9008` | `15.3%` | `0.00%` | `19.49%` | `26.75%` |
| `Book1.xlsx` P3 (Brand Tail) | `5 vs 5` | `94.20%` | `94.36%` | `2.39` | `0.9731` | `5.7%` | `0.00%` | `1.94%` | `4.53%` |
| `Book1.xlsx` P4 (Sheet2 Grid L) | `5 vs 5` | `98.44%` | `98.58%` | `1.16` | `0.9651` | `1.5%` | `0.04%` | `4.55%` | `66.61%` |
| `Book1.xlsx` P5 (Sheet2 Grid R) | `5 vs 5` | `99.92%` | `99.93%` | `0.03` | `0.9978` | `0.1%` | `0.00%` | `9.72%` | `69.52%` |
| `weekly_timesheet.xlsx` P1..P3 | `3 vs 3` | `90.38–99.33%` | `91.92–99.38%` | `0.78–5.00` | `0.8385–0.9871` | `1.0–23.4%` | `36.70–64.22%` | `40.49–66.64%` | `72.41–90.45%` |
| `travel_expenses_tracker.xlsx` P1..P3 | `3 vs 3` | `84.62–98.17%` | `86.93–98.45%` | `2.11–17.32` | `0.7126–0.9649` | `1.7–15.4%` | `0.30–13.20%` | `9.05–17.35%` | `53.32–65.00%` |
| `yearly_calendar.xlsx` P1..P2 | `2 vs 2` | `62.76–90.34%` | `85.45–96.71%` | `2.87–12.58` | `0.6779–0.9256` | `12.0–44.3%` | `16.41–20.23%` | `67.14–72.64%` | `83.32–87.60%` |
| `crossword.xlsx` P1 | `1 vs 1` | `90.98%` | `91.83%` | `7.75` | `0.8638` | `8.7%` | `0.62%` | `6.41%` | `34.38%` |
| `event_calendar.xlsx` P1..P8 | `8 vs 8` | `86.85–98.68%` | `87.96–98.78%` | `0.62–7.88` | `0.6913–0.9658` | `2.0–21.0%` | `28.89–40.58%` | `35.06–44.92%` | `70.22–77.51%` |
| `MergeCell.xlsx` P1 | `1 vs 1` | `99.36%` | `99.43%` | `0.81` | `0.9835` | `0.6%` | `0.25%` | `6.36%` | `54.80%` |
| `SharedStrings.xlsx` P1..P2 | `2 vs 2` | `99.84–99.99%` | `99.86–99.99%` | `0.01–0.10` | `0.9978–0.9998` | `0.0–0.3%` | `0.00–50.41%` | `4.11–55.97%` | `58.90–79.62%` |
| `SampleSS.xlsx` P1..P2 | `2 vs 2` | `99.38–99.68%` | `99.45–99.72%` | `0.36–0.70` | `0.9860–0.9927` | `0.3–0.7%` | `0.18–11.63%` | `7.45–18.25%` | `52.14–61.56%` |

*(Full per-page PNG and PDF 1.7 measurements are emitted to `target/visual-regression/visual_parity_summary.json` alongside 3-panel contact sheets.)*

## `@xlsx6/studio` WebAssembly Package & ConsorsOffice Embed Contract

`web-demo/` is a publishable zero-dependency ESM + TypeScript declarations package (`@xlsx6/studio@0.1.0`) backed by the freshly compiled `xlsx6-wasm` `cdylib` (`web-demo/xlsx6_wasm.wasm`, `5,567,481` bytes, `0` imports, `22` exports, Fail-Closed SHA-256 `PROVENANCE.json`):

- **ConsorsOffice Embed Protocol (`web-demo/embed/protocol.ts`, `web-demo/embed/host-fonts.ts`)**: `xlsx6-connect` `MessagePort` handshake, `ready`, `loadFile` (up to `64 MiB` transferable), `createBlankDocument`, `exportXlsx`/`exportOds`/`exportCsv`/`exportPdf`, `verifyBytes`, `getDocumentState`, `notifySaved`, `getPrintPages`, `renderPage`, `chrome.set`, `automation.execute`, `setShellContext`, `setDragOver`, `getCaretRect`, `host-fonts-v1`, `document-change-events-v1`, `shell_shortcut`, `shell_command`.
- **Framework Adapters**: React (`adapters/react.js`), Vue (`adapters/vue.js`), and Custom Element Web Component (`adapters/web-component.js`) with `.d.ts` declarations.
- **Native CLI PNG == Browser WASM RGBA8 Parity**: verified **100.000% `0-LSB` exact** (`0` differing bytes across `3,446,784` RGBA bytes on `phase4_dx.xlsx` P1 with identical TrueType font bytes via `xlsx6_register_font_bytes`).

```bash
# Build fresh wasm32 cdylib + PROVENANCE.json, run Node tests, verify tarball, launch CSP-safe Studio
npm run build:wasm
npm run verify:provenance
npm test
npm run pack:check
npm run dev
```

## Benchmarks, Testing & CLI

Pure-Rust benchmarks (`cargo bench --workspace --locked`, `crates/xlsx6/benches/engine_benchmarks.rs`):
- `hier_bit_tree64_insert_scan_10k`: `362.05 us/iter`
- `robin_hood_lookup_10k_probes`: `109.55 us/iter`
- `calc_query_optimizer_plan_and_recalc`: `243.80 us/iter`
- `ooxml_streaming_sax_5k_rows`: `3,668.40 us/iter`
- `truetype_render_sheet_page_96dpi`: `376.00 us/iter`

Workspace tests (`XLSX6_REQUIRE_SOFFICE=1 cargo test --release --workspace --locked`): **`527 passed; 0 failed`** across **`53`** suites (including shrinking property tests + 1,200-case structured mutation fuzzer in `proptest_and_fuzz.rs`, `Send + Sync` API tests, and the 777-fixture Fail-Closed differential suite).

```bash
# Build the standalone zero-dependency CLI binary
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

# Evaluate, inspect, explain cost plan, render PNG/PDF, verify 777-fixture corpus, and benchmark
./target/release/xlsx6 eval artifacts/phase4_dx.xlsx --cell "P&L!E15"
./target/release/xlsx6 explain-plan artifacts/phase4_dx.xlsx
./target/release/xlsx6 render artifacts/phase4_dx.xlsx --out-dir ./out_png --dpi 144
./target/release/xlsx6 pdf artifacts/phase4_dx.xlsx --out ./out.pdf
./target/release/xlsx6 verify-corpus
./target/release/xlsx6 bench --rows 5000

# Verify clean-room audit, LibreOffice Calc differential oracle, and enforced visual parity gates
python3 scripts/cleanroom_audit.py
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 --strict-pages --min-ssim 0.85 --min-w16 92.0 --min-fg-w16 32.0 --min-fg-w16-1px 62.0
```

### Fluent Rust Builder Example

```rust
use xlsx6::{RenderPageOptions, Style, WorkbookBuilder, WorkbookRenderExt, FontRegistry};

let mut wb = WorkbookBuilder::new("Summary")
    .header_row(1, &["Item", "Qty", "Unit Price", "Total"])
    .set("A2", "Widget").set("B2", 12.0).set("C2", 24.50).formula("D2", "=B2*C2")
    .style_cell("A1:D1", Style::new().bold().fill("#1F4E78").color("#FFFFFF"))
    .build()?;
wb.recalculate_all();
let mut fonts = FontRegistry::load_system_defaults();
let pages = wb.render_workbook_pages(&mut fonts, &RenderPageOptions::default())?;
```

## CI / Regression / Release Workflows

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml): `rustfmt`, `clippy -D warnings`, `rustdoc -D warnings`, `cleanroom_audit.py`, full workspace tests on Linux & macOS, `wasm32-unknown-unknown` `cdylib` build, `PROVENANCE.json` Fail-Closed check, `npm test`, and `npm pack --dry-run`.
- [`.github/workflows/regression.yml`](.github/workflows/regression.yml): 777-fixture SHA-256 manifest + Fail-Closed differential verification (`XLSX6_REQUIRE_SOFFICE=1`), pure-Rust `cargo bench`, headless LibreOffice Calc recalculation oracle, and 10-workbook visual parity gate with `--strict-pages --min-ssim 0.85 --min-w16 92.0 --min-fg-w16 32.0 --min-fg-w16-1px 62.0`.
- [`.github/workflows/release.yml`](.github/workflows/release.yml): tag-triggered (`v*`) cross-platform `xlsx6` CLI binaries, `xlsx6-wasm` bundle, `@xlsx6/studio` npm tarball + `PROVENANCE.json`, and `SHA256SUMS` GitHub Release publishing.
