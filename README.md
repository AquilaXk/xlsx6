# xlsx6 — Clean-Room Pure-Rust Spreadsheet Core Engine

`xlsx6` is a zero-dependency, `#![forbid(unsafe_code)]` pure-Rust spreadsheet calculation, editing, OOXML/BIFF8/ODS/CSV/PDF I/O, TrueType rendering, and analytics engine targeting native binaries and `wasm32-unknown-unknown` (`@xlsx6/studio`).

## 9-Crate Layered Workspace Architecture

Every pure-Rust crate enforces `#![forbid(unsafe_code)]` (`xlsx6-wasm` enforces `#[cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` with `0` `unsafe` blocks), `9/9` crates inherit `[lints] workspace = true`, `0` external Cargo dependencies (`Cargo.lock` contains only the 9 workspace crates), `0` legacy `mod.rs` files, `0` file-level `#![allow(clippy::...)]` suppressions across `src/`, `0` `pub fn -> Result<_, String>`, `0` source files above `1,500` LOC (max `1,423` LOC), `Display + std::error::Error` on 100% of public error types, `#[non_exhaustive]` on extensible public enums (`CalcError`, `GridError`, `EngineError`, `OoxmlError`, `CryptoError`, `FontError`, `RasterError`), `58.4%` public item rustdoc coverage (`1,627/2,788`), and `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` exit `0`.

| Crate | `src/` Files | `src/` LOC | Test/Bench LOC | Primary Responsibilities |
|---|---:|---:|---:|---|
| `xlsx6-grid` | `51` | `24,370` | `1,628` | `HierBitTree64` 3-level 64-bit sparse bitboards, `HierColZoneMap`, 2D STR R-Tree `RectSpatialIndex`, `EpochCacheStore`, delta-varint `SheetUndoJournal`, ECMA-376 number/date formatter, conditional formatting, AutoFilter, Unicode/CJK/Hangul/DIN 5007 `locale_collation` |
| `xlsx6-formula` | `75` | `55,266` | `4,458` | 508 synchronized spreadsheet functions (6 locales: `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`), Dynamic Arrays & `#SPILL!`, 64-bit packed `PackedOp` bytecode VM + `DirtyBitboardPropagator`, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer` (`CostModel` + `EXPLAIN`), `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, `statistical_engine`, `financial_engine`, `timeseries_engine` (ARIMA/STL/Kalman/HP/GARCH/FFT), `symbolic_algebra`, rich span diagnostics |
| `xlsx6-ooxml` | `31` | `17,398` | `1,113` | Fail-Closed ZIP64 + bounded DEFLATE (`128 MiB`/`512 MiB`/`200:1`), 64-bit SWAR XML/CSV lexer (`swar_lexer`), low-memory `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML `color_transform`, bidirectional `pivot_ooxml` & `chart_ooxml` |
| `xlsx6-edit` | `52` | `37,168` | `14,059` | Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder` DX SDK, Undo/Redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, GoalSeek, LCS 3-way semantic diff/merge, collaborative CRDT ops |
| `xlsx6-formats` | `17` | `13,102` | `424` | BIFF8 `.xls` RPN codec & OLE2 writer, styled OpenDocument `.ods` & OpenFormula codec, RFC 4180 / Korean CP949 CSV codec, HTML5/GFM/LaTeX/SQL exporters, Two-Phase Simplex LP / MILP / L-BFGS-B solver, PowerQuery M-expression ETL, OLAP cube engine, Holt-Winters ETS & Monte Carlo simulation, dense linear algebra & FFT (`WorkbookFormatsExt`) |
| `xlsx6-render` | `17` | `13,897` | `1,002` | Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer (`ttf_engine`), BiDi/UAX #14/Kinsoku shaping (`ttf_shaping`), pure-Rust baseline & progressive (`SOF0`/`SOF2`) JPEG decoder (`jpeg_decode`), AA `vector_canvas`, `ooxml_drawing_io` & `chart_renderer`, worksheet `<picture>` background tiling, horizontal/vertical print pagination & tiling (`sheet_renderer`), embedded TrueType `/FontFile2` subset + chart/background XObject PDF 1.7 exporter (`pdf_subset`, `pdf_export`), `WorkbookRenderExt` |
| `xlsx6` | `1` | `64` | `5,197` | Ergonomic public facade crate re-exporting core workspace types, `Send + Sync` API tests, syntax/AST-aware shrinking property tests + structured mutation fuzzer (`proptest_and_fuzz.rs`), 1,135-fixture Fail-Closed differential suite, and pure-Rust `benches/engine_benchmarks.rs` |
| `xlsx6-cli` | `1` | `582` | `358` | Standalone `xlsx6` CLI binary (`eval`, `inspect`, `render`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) with direct end-to-end integration tests |
| `xlsx6-wasm` | `3` | `2,008` | `328` | Pure-Rust `cdylib` + `rlib` WASM engine (`wasm32-unknown-unknown`, `0` imports, `22` exports): 64 MiB dynamic staging buffers, multi-session handles, zero-copy RGBA8 TrueType rendering, `host-fonts-v1` font registration (`xlsx6_register_font_bytes`), and 19/19 host office shell embed RPCs (incl. `read_paragraph_range` & `apply_copilot_edits`) |
| **Workspace Total** | **`248` (`296` incl. tests/benches)** | **`163,870`** | **`28,567`** | **`0` external Cargo dependencies; max `src/` file `1,423` LOC; `0` `unsafe` blocks; `0` prod `.unwrap()`; `21.8%` test/prod code LOC** |

### Hard Guarantees (Enforced in CI & `scripts/cleanroom_audit.py`)
- **Zero external Cargo dependencies**: `Cargo.lock` contains the 9 workspace crates only (`0` third-party crates; enforced via `deny.toml` and `cleanroom_audit.py`).
- **100% safe Rust**: `0` `unsafe` blocks across all 295 Rust files, `0` non-test `.unwrap()` or `todo!()` calls, `0` legacy `mod.rs` files, `0` `#![allow(clippy::...)]` suppressions in `src/`.
- **Zero warnings**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`, and `cargo check --workspace --target wasm32-unknown-unknown --locked`.
- **Fail-Closed security**: ZIP bomb/ratio ceilings, path-traversal & duplicate-entry rejection, XML depth caps, and `<!DOCTYPE`/`<!ENTITY` XXE blocking across OOXML, ODS, and streaming SAX paths.
- **License**: `MIT OR Apache-2.0` (see [`LICENSE`](LICENSE) and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)).

## External Permissive Corpus & Differential Verification (`1,135` Fixtures)

`tests/fixtures/external/` vendors **1,135 real-world `.xlsx`/`.xlsm`/`.xls`/`.xltx` workbooks** (`1,128` unique SHA-256 digests: `701` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx`) from permissive upstream corpora (`Apache-2.0`, `MIT OR Apache-2.0`, `BSD-3-Clause`; full legal attributions in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)) verified by SHA-256 and byte length in [`tests/fixtures/external/MANIFEST.sha256.tsv`](tests/fixtures/external/MANIFEST.sha256.tsv):

- **Permissive upstream corpus A (`Apache-2.0`)**: **`788 / 788` (100%)** (`354` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx` — including all 14 ClusterFuzz/xmlbomb security fixtures)
- **Permissive upstream corpus B (`MIT OR Apache-2.0`)**: **`336 / 336` (100%)** `.xlsx`
- **Permissive upstream corpus C (`BSD-3-Clause`)**: `9 / 9` `.xlsx`
- **Permissive upstream corpus D (`Apache-2.0`)**: **`2 / 2` (100%)** `.xlsx`

`crates/xlsx6/tests/external_corpus_differential.rs` accounts for **every single fixture (`1,135 / 1,135`) Fail-Closed with zero silent skips**:
- **`684 / 684`** valid `.xlsx`/`.xlsm`/`.xltx` decoded, recalculated, and multi-sheet / multi-cell / formula roundtripped cleanly.
- **`399 / 399`** valid legacy BIFF8 `.xls` containers decoded cleanly.
- **`26 / 26`** intentionally malformed / XXE (`CVE-2014-3529`) / xmlbomb / ClusterFuzz / duplicate-ZIP / row-overflow DoS `.xlsx` fixtures rejected Fail-Closed.
- **`6 / 6`** OLE2 MS-OFFCRYPTO encrypted `.xlsx` containers rejected Fail-Closed in the unauthenticated OOXML decoder.
- **`20 / 20`** intentionally malformed / ClusterFuzz / pre-OLE2 `.xls` fixtures rejected Fail-Closed.
- **Non-volatile formula differential parity**: **`121,655 / 121,655` (`100.000%`)** evaluated formulas match cached spreadsheet values with **`0` unexpected `#NAME?` errors**.
- **Headless reference spreadsheet engine oracle (`scripts/oracle_verify.py` & `XLSX6_REQUIRE_SOFFICE=1`)**: strips all cached `<v>` values, recalculates fresh in the headless reference spreadsheet engine, and fails closed if `soffice` errors or omits output.

## TrueType Vector Rendering, PDF 1.7 & Honest Visual Parity vs Reference Suite

`xlsx6-render` renders worksheets directly to anti-aliased RGBA/PNG and embedded TrueType `/FontFile2` subset PDF 1.7 using its own pure-Rust SFNT parser, 8x vertical supersampled analytic scanline rasterizer, pure-Rust baseline (`SOF0`) + progressive (`SOF2`) JPEG decoder for `<picture>` worksheet background tiling, Normal-font MDW column-width calibration, synchronized horizontal & vertical print-page tiling across PNG and PDF, shared border conflict resolution, conditional formatting DataBars/IconSets, sparklines, hyperlink underlines, and embedded OOXML charts (with titles, legends, Y-axis ticks/gridlines, X-axis categories, and data labels in both PNG and PDF).

Honest external visual parity measured by zero-pip [`scripts/visual_parity_calc.py`](scripts/visual_parity_calc.py) against a headless reference spreadsheet engine (`soffice --headless --convert-to pdf` + `pdftoppm -r 96`) across **10 multi-source workbooks (30 pages)** using **true bidirectional symmetric `FG +/-1px`** (`(ref->act) AND (act->ref)`) with enforced gates `--strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0`:

- **Aggregate (10 workbooks, 30 pages, `pages_match = 10/10`)**:
  - Whole page: `exact = 92.60%`, `within16 = 95.17%`, `SSIM = 0.8947`, `MAE = 4.13`
  - Foreground-only (non-white union): `FG exact = 26.01%`, `FG within16 = 40.05%`, `FG +/-1px (symmetric) = 47.48%`, `FG MAE = 55.96`

| Workbook / Page | Pages (Ref vs xlsx6) | Whole `exact` | Whole `w16` | Whole MAE | SSIM | FG Area | FG `exact` | FG `w16` | FG `+/-1px` (sym) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `phase4_dx.xlsx` P1 (PNG / PDF) | `3 vs 3` | `92.21%` / `91.97%` | `93.58%` / `92.74%` | `6.83` / `7.99` | `0.8544` / `0.8311` | `26.1%` | `70.39%` / `69.51%` | `75.41%` / `72.23%` | `84.70%` / `86.70%` |
| `phase4_dx.xlsx` P2 (PNG / PDF) | `3 vs 3` | `97.06%` / `97.04%` | `97.67%` / `97.28%` | `2.51` / `2.76` | `0.9590` / `0.9414` | `7.2%` | `59.87%` / `59.75%` | `67.78%` / `62.46%` | `78.77%` / `80.71%` |
| `phase4_dx.xlsx` P3 (PNG / PDF) | `3 vs 3` | `93.73%` / `93.94%` | `95.14%` / `94.73%` | `4.98` / `5.30` | `0.8860` / `0.8766` | `19.4%` | `68.03%` / `69.00%` | `75.00%` / `72.81%` | `84.21%` / `85.67%` |
| `Book1.xlsx` P1 (PNG / PDF) | `5 vs 5` | `74.29%` / `77.39%` | `92.52%` / `92.63%` | `6.48` / `6.37` | `0.9218` / `0.9261` | `31.3%` | `17.96%` / `27.89%` | `76.11%` / `76.47%` | `76.81%` / `76.96%` |
| `Book1.xlsx` P2 (PNG / PDF) | `5 vs 5` | `85.18%` / `88.61%` | `95.82%` / `95.76%` | `2.94` / `2.85` | `0.9153` / `0.9215` | `15.3%` | `3.75%` / `27.61%` | `72.78%` / `72.47%` | `74.57%` / `73.81%` |
| `Book1.xlsx` P3 (PNG / PDF) | `5 vs 5` | `89.92%` / `92.25%` | `94.81%` / `94.84%` | `2.25` / `2.21` | `0.9656` / `0.9718` | `10.4%` | `3.39%` / `26.10%` | `50.26%` / `50.57%` | `50.97%` / `50.96%` |
| `Book1.xlsx` P4..P5 | `5 vs 5` | `98.44–99.92%` | `98.58–99.93%` | `0.03–1.16` | `0.9651–0.9978` | `0.1–1.5%` | `0.00–0.04%` | `4.55–9.72%` | `12.19–16.17%` |
| `weekly_timesheet.xlsx` P1..P3 | `3 vs 3` | `90.38–99.33%` | `91.92–99.38%` | `0.78–5.00` | `0.8385–0.9871` | `1.0–23.4%` | `36.70–64.22%` | `40.49–66.64%` | `44.05–70.40%` |
| `travel_expenses_tracker.xlsx` P1..P3 | `3 vs 3` | `84.62–98.17%` | `86.93–98.45%` | `2.11–17.32` | `0.7126–0.9649` | `1.7–15.4%` | `0.30–13.20%` | `9.05–17.35%` | `23.23–30.41%` |
| `yearly_calendar.xlsx` P1..P2 | `2 vs 2` | `62.76–90.34%` | `85.45–96.71%` | `2.87–12.58` | `0.6779–0.9256` | `12.0–44.3%` | `16.41–20.23%` | `67.14–72.64%` | `71.44–78.67%` |
| `crossword.xlsx` P1 | `1 vs 1` | `90.98%` | `91.83%` | `7.75` | `0.8638` | `8.7%` | `0.62%` | `6.41%` | `11.11%` |
| `event_calendar.xlsx` P1..P8 | `8 vs 8` | `86.85–98.68%` | `87.96–98.78%` | `0.62–7.88` | `0.6913–0.9658` | `2.0–21.0%` | `28.89–40.58%` | `35.06–44.92%` | `39.14–52.58%` |
| `MergeCell.xlsx` P1 | `1 vs 1` | `99.36%` | `99.43%` | `0.81` | `0.9835` | `0.6%` | `0.25%` | `6.36%` | `15.45%` |
| `SharedStrings.xlsx` P1..P2 | `2 vs 2` | `99.84–99.99%` | `99.86–99.99%` | `0.01–0.10` | `0.9978–0.9998` | `0.0–0.3%` | `0.00–50.41%` | `4.11–55.97%` | `23.29–63.58%` |
| `SampleSS.xlsx` P1..P2 | `2 vs 2` | `99.38–99.68%` | `99.45–99.72%` | `0.36–0.70` | `0.9860–0.9927` | `0.3–0.7%` | `0.18–11.63%` | `7.45–18.25%` | `20.35–30.94%` |

*(Full per-page PNG and PDF 1.7 measurements are emitted to `target/visual-regression/visual_parity_summary.json` alongside 3-panel contact sheets.)*

## `@xlsx6/studio` WebAssembly Package & Host Office Shell Embed Contract

`web-demo/` is a publishable zero-dependency ESM + TypeScript declarations package (`@xlsx6/studio@0.1.0`) backed by the freshly compiled `xlsx6-wasm` `cdylib` (`web-demo/xlsx6_wasm.wasm`, `0` imports, `22` exports, `0` host paths via `--remap-path-prefix`, Fail-Closed SHA-256 `PROVENANCE.json` across `21` artifacts):

- **Host Office Shell Embed Protocol — 19/19 RPCs (`web-demo/embed/protocol.ts`, `web-demo/embed/host-fonts.ts`)**: `xlsx6-connect` `MessagePort` handshake with `isUsableParentOrigin`, `ready`, `loadFile` (up to `64 MiB` transferable), `createBlankDocument`, `exportXlsx`/`exportOds`/`exportCsv`/`exportPdf`, `verifyBytes`, `getDocumentState`, `notifySaved`, `getPrintPages`, `renderPage`, `readParagraphRange`, `applyCopilotEdits`, `chrome.set`, `automation.execute`, `setShellContext`, `setDragOver`, `getCaretRect`, `enableHostFonts`, `hostFontsReply` (`host-fonts-v1` / `shell_fonts` `schemaVersion: 1`), `document-change-events-v1`, inbound & outbound `shell_shortcut` / `shell_command`.
- **Framework Adapters & GPU Renderer**: React (`adapters/react.js`, zero-copy RGBA8 `ImageData`), Vue 3 (`adapters/vue.js`, single `onMounted` lifecycle + clean unmount destroy), Custom Element Web Component (`adapters/web-component.js`, full `attributeChangedCallback`), and WebGPU page renderer with automatic Canvas2D fallback (`adapters/webgpu.js`, 256-byte row alignment).
- **Native CLI PNG == Browser WASM RGBA8 Parity**: verified **100.000% `0-LSB` exact** (Fail-Closed, `0` skipped tests) with identical TrueType font bytes via `xlsx6_register_font_bytes`.

```bash
# Build fresh wasm32 cdylib + PROVENANCE.json, run Node tests, verify tarball, smoke-check Studio server
cd web-demo
npm run build:wasm
npm run verify:provenance
npm test
npm run pack:check
node ./dev-server.mjs --check
```

## Benchmarks, Testing & CLI

Pure-Rust benchmarks (`cargo bench --workspace --locked`, `crates/xlsx6/benches/engine_benchmarks.rs`):
- `hier_bit_tree64_insert_scan_10k`
- `robin_hood_lookup_10k_probes`
- `calc_query_optimizer_plan_and_recalc`
- `ooxml_streaming_sax_5k_rows`
- `truetype_render_sheet_page_96dpi`

Workspace tests (`XLSX6_REQUIRE_SOFFICE=1 cargo test --release --workspace --locked`): **`668` Rust tests passed (`0` failed, `0` ignored)** (including 12 direct `xlsx6-cli` end-to-end integration tests, AST-aware formula shrinking property tests + 1,200-case structured mutation fuzzer in `proptest_and_fuzz.rs`, `Send + Sync` API tests, and the 1,135-fixture Fail-Closed differential suite) plus **`9 / 9` Node/WASM/Embed Bridge tests passed (`0` skipped)**.

```bash
# Build the standalone zero-dependency CLI binary
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

# Evaluate, inspect, explain cost plan, render PNG/PDF, verify 1,135-fixture corpus, and benchmark
./target/release/xlsx6 eval artifacts/phase4_dx.xlsx --cell "P&L!E15"
./target/release/xlsx6 explain-plan artifacts/phase4_dx.xlsx
./target/release/xlsx6 render artifacts/phase4_dx.xlsx --out-dir ./out_png --dpi 144
./target/release/xlsx6 pdf artifacts/phase4_dx.xlsx --out ./out.pdf
./target/release/xlsx6 verify-corpus
./target/release/xlsx6 bench --rows 5000

# Verify clean-room audit, headless reference engine differential oracle, and enforced visual parity gates
python3 scripts/cleanroom_audit.py
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 --strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0
```

### Fluent Rust Builder Example

```rust
use xlsx6::{FontRegistry, Formula, RenderPageOptions, Style, WorkbookBuilder, WorkbookRenderExt};

let header = Style::new().bold().fill("#1F4E78").color("#FFFFFF");
let mut wb = WorkbookBuilder::new("Summary")
    .header_row("A1", &["Item", "Qty", "Unit Price", "Total"], Some(&header))?
    .cell("A2", "Widget")?.cell("B2", 12.0)?.cell("C2", 24.50)?
    .cell("D2", Formula("=B2*C2"))?
    .build();
wb.recalculate_all();
let mut fonts = FontRegistry::load_system_defaults();
let pages = wb.render_workbook_pages(&mut fonts, &RenderPageOptions::default())?;
```

## CI / Security / Regression / Release Workflows

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml): `Cargo.lock` sync & MSRV (`1.80.0`) verification, `rustfmt`, `clippy -D warnings`, `rustdoc -D warnings`, `cleanroom_audit.py`, full workspace tests on Linux/macOS/Windows, deterministic `wasm32-unknown-unknown` `cdylib` build verified against committed `PROVENANCE.json`, `npm test`, `npm pack --dry-run`, `node web-demo/dev-server.mjs --check`, and SonarCloud LCOV coverage scan.
- [`.github/workflows/security.yml`](.github/workflows/security.yml): pinned Trivy filesystem/secret/misconfiguration SARIF & Fail-Closed `CRITICAL`/`HIGH` gate plus pinned Semgrep SAST scan across Rust, TypeScript, JavaScript, GitHub Actions, and secrets.
- [`.github/workflows/regression.yml`](.github/workflows/regression.yml): 1,135-fixture SHA-256 manifest + Fail-Closed differential verification (`XLSX6_REQUIRE_SOFFICE=1`), pure-Rust `cargo bench`, headless reference engine recalculation oracle, and 10-workbook visual parity gate with `--strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0`.
- [`.github/workflows/release.yml`](.github/workflows/release.yml): tag-triggered (`v*`) 4-target native `xlsx6` CLI archives, deterministic `xlsx6-wasm` bundle + standalone `.wasm`, verified `@xlsx6/studio` npm tarball + `PROVENANCE.json`, CycloneDX 1.5 SBOM, `SHA256SUMS.txt` GitHub Release publishing, and OIDC-provenance `npm publish --provenance --access public`.

## Community & Governance

- [`CONTRIBUTING.md`](CONTRIBUTING.md) · [`SECURITY.md`](SECURITY.md) · [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) · [`CHANGELOG.md`](CHANGELOG.md) · [`CLEANROOM_CHARTER.md`](CLEANROOM_CHARTER.md) · [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)
