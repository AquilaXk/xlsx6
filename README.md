<h1 align="center">xlsx6</h1>

<p align="center">
  Clean-room, zero-dependency pure-Rust spreadsheet calculation, editing, codec, and TrueType rendering engine for native binaries and WebAssembly.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/xlsx6?include_prereleases&style=flat-square"></a>
  <a href="https://www.npmjs.com/package/@aquilaxk/xlsx6-wasm"><img alt="npm" src="https://img.shields.io/npm/v/%40aquilaxk%2Fxlsx6-wasm?style=flat-square&logo=npm&label=npm"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#quick-start"><b>Quick start</b></a> ·
  <a href="#npm--webassembly-sdk"><b>npm SDK</b></a> ·
  <a href="#architecture"><b>Architecture</b></a> ·
  <a href="#development"><b>Development</b></a> ·
  English | <a href="README.ko.md">한국어</a>
</p>

`xlsx6` is a 9-crate, `#![forbid(unsafe_code)]`, zero-external-dependency pure-Rust spreadsheet engine targeting standalone native binaries (`xlsx6` CLI) and `wasm32-unknown-unknown` ([`@aquilaxk/xlsx6-wasm`](https://www.npmjs.com/package/@aquilaxk/xlsx6-wasm)).

## Highlights

- **Zero external Cargo dependencies and 100% safe Rust.** `Cargo.lock` holds only the 9 workspace crates (`0` third-party crates), `0` `unsafe` blocks across 296 Rust files, `0` non-test `.unwrap()` calls, `0` legacy `mod.rs` files, and `0` file-level `#![allow(clippy::...)]` suppressions in `src/`.
- **508 synchronized spreadsheet functions across 6 locales.** Supports `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, and `es-ES`, Dynamic Arrays with `#SPILL!`, a 64-bit packed bytecode VM with dirty-bitboard propagation, `RobinHoodLookupIndex`, a cost-based query optimizer (`EXPLAIN`), matrix/SVD/`GROUPBY`/`PIVOTBY`, statistical, financial, time-series, and symbolic algebra engines.
- **Multi-format codecs and analytics.** Reads and writes OOXML (`.xlsx`/`.xlsm`/`.xltx`), legacy BIFF8 (`.xls`), OpenDocument (`.ods`/OpenFormula), RFC 4180 and Korean CP949 CSV, HTML5/GFM/LaTeX/SQL, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-CBC), PivotTables, AutoFilter, Data Validation, GoalSeek, LP/MILP/L-BFGS-B optimization, ETL, OLAP cubes, and collaborative CRDT ops.
- **Pure-Rust TrueType rendering and PDF 1.7 export.** Built-in SFNT/TTC parser, 8x supersampled analytic rasterizer, BiDi/UAX #14/Kinsoku shaping, baseline and progressive (`SOF0`/`SOF2`) JPEG decoding, anti-aliased vector charts and sparklines, synchronized PNG/PDF print pagination, and embedded TrueType `/FontFile2` subset PDF 1.7 export.
- **Fail-Closed untrusted input security.** Enforces ZIP64 entry counts, uncompressed size caps (`128 MiB` per entry, `512 MiB` per archive), `200:1` compression ratio ceilings, path-traversal and duplicate-entry rejection, XML nesting limits, and `<!DOCTYPE`/`<!ENTITY` XXE blocking. Verified Fail-Closed across **1,135 real-world workbooks** with **121,655 / 121,655 (`100.000%`)** non-volatile formula parity.
- **Deterministic WebAssembly SDK (`@aquilaxk/xlsx6-wasm`).** Zero-import `wasm32-unknown-unknown` `cdylib` (`22` exports, `64 MiB` staging buffers, `--remap-path-prefix`, SHA-256 `PROVENANCE.json`), React/Vue/Web Component/WebGPU adapters, 19/19 host office shell `MessagePort` embed RPCs with `host-fonts-v1`, and verified **100.000% `0-LSB`** Native CLI PNG == Browser WASM RGBA8 render parity.

## Quick start

Requirements: Rust `1.80+` for native crates and CLI, and Node.js `24+` for `@aquilaxk/xlsx6-wasm` and the local Studio server.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/xlsx6.git
cd xlsx6
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

# Evaluate a formula, inspect the optimizer plan, render PNG pages, export PDF 1.7, and verify corpus
./target/release/xlsx6 eval artifacts/phase4_dx.xlsx --cell "P&L!E15"
./target/release/xlsx6 explain-plan artifacts/phase4_dx.xlsx
./target/release/xlsx6 render artifacts/phase4_dx.xlsx --out-dir ./out_png --dpi 144
./target/release/xlsx6 pdf artifacts/phase4_dx.xlsx --out ./out.pdf
./target/release/xlsx6 verify-corpus
./target/release/xlsx6 bench --rows 5000
```

### npm SDK and local Studio

```bash
npm install @aquilaxk/xlsx6-wasm
```

To run the CSP-hardened local WebAssembly Studio from this repository:

```bash
npm run dev            # http://127.0.0.1:4176 (CSP + COOP/COEP)
```

<details>
<summary>Fluent Rust workbook builder example</summary>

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

</details>

## npm & WebAssembly SDK

[`@aquilaxk/xlsx6-wasm`](web-demo/README.md) packages the compiled `xlsx6-wasm` `cdylib` (`0` imports, `22` exports, `0` host-path leaks) with zero-dependency ESM modules, TypeScript declarations, framework adapters (`react`, `vue`, `web-component`, `webgpu`), and the 19/19 host office shell `MessagePort` embed bridge (`host-fonts-v1`, `document-change-events-v1`, `readParagraphRange`, `applyCopilotEdits`).

```ts
import fs from 'node:fs';
import { loadXlsx6Wasm } from '@aquilaxk/xlsx6-wasm';

const engine = await loadXlsx6Wasm();
const session = engine.createBlankSession();

session.registerFontBytes(
  fs.readFileSync('/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf')
);
session.loadFile(fs.readFileSync('artifacts/phase4_dx.xlsx'), 'xlsx');
session.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '=SUM(B3:B12)' });
session.recalculate();

const page = session.renderPageRgba(0, 0, 96, { copy: true });
const exported = session.exportPdf();
fs.writeFileSync('out.pdf', exported.binary);
console.log(`Rendered ${page.width}x${page.height} RGBA8 and ${exported.binary.byteLength}B PDF`);

session.destroy();
```

See [web-demo/README.md](web-demo/README.md) for sub-path exports, host embed `MessagePort` setup, and font bridge usage.

## Architecture

`xlsx6` is split into 9 layered crates with strict downward dependencies. Every crate enforces `#![forbid(unsafe_code)]` (`xlsx6-wasm` uses `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` with `0` `unsafe` blocks), inherits `[lints] workspace = true` and MSRV `1.80`, implements `Display + std::error::Error` on 100% of public error types, marks extensible public error enums `#[non_exhaustive]`, and builds with `RUSTDOCFLAGS="-D warnings"`.

<details>
<summary>Repository layout</summary>

```
xlsx6/
├── crates/
│   ├── xlsx6-grid/          # Sparse 64-bit bitboards, STR R-Tree, undo journal, number/date format, collation
│   ├── xlsx6-formula/       # 508 formulas (6 locales), Dynamic Arrays, bytecode VM, cost optimizer, analytics
│   ├── xlsx6-ooxml/         # Fail-Closed ZIP64/DEFLATE, SWAR XML/CSV lexer, streaming SAX, Agile Encryption
│   ├── xlsx6-edit/          # WorkbookEngine, WorkbookBuilder, action bus, PivotTables, GoalSeek, 3-way diff, CRDT
│   ├── xlsx6-formats/       # BIFF8 .xls, OpenDocument .ods, CSV/CP949, HTML/LaTeX/SQL, LP/MILP, ETL, OLAP
│   ├── xlsx6-render/        # Pure-Rust SFNT/TTC parser, 8x rasterizer, JPEG decoder, charts, PDF 1.7 subsetting
│   ├── xlsx6/               # Public facade crate, property/fuzz tests, 1,135-fixture corpus suite, benchmarks
│   ├── xlsx6-cli/           # Standalone zero-dependency xlsx6 CLI binary and end-to-end tests
│   └── xlsx6-wasm/          # Deterministic wasm32-unknown-unknown cdylib (0 imports, 22 exports)
├── web-demo/                # @aquilaxk/xlsx6-wasm npm package, embed bridge, adapters, Studio UI, PROVENANCE.json
├── scripts/                 # Clean-room audit, headless differential oracle, and visual parity gates
├── tests/fixtures/external/ # 1,135 SHA-256 verified permissive-licensed external spreadsheet fixtures
├── artifacts/               # Showcase workbooks used in CLI, oracle, and 0-LSB parity checks
└── .github/workflows/       # CI, Security (Trivy/Semgrep), Regression & Visual Parity, Release & npm OIDC
```

</details>

| Crate | `src/` Files | `src/` LOC | Test/Bench LOC | Primary Responsibilities |
|---|---:|---:|---:|---|
| `xlsx6-grid` | `51` | `24,370` | `1,628` | `HierBitTree64` 3-level 64-bit sparse bitboards, `HierColZoneMap`, 2D STR R-Tree `RectSpatialIndex`, `EpochCacheStore`, delta-varint `SheetUndoJournal`, ECMA-376 number/date formatter, conditional formatting, AutoFilter, Unicode/CJK/Hangul/DIN 5007 `locale_collation` |
| `xlsx6-formula` | `75` | `55,266` | `4,458` | 508 synchronized spreadsheet functions (6 locales: `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`), Dynamic Arrays & `#SPILL!`, 64-bit packed `PackedOp` bytecode VM + `DirtyBitboardPropagator`, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer` (`CostModel` + `EXPLAIN`), `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, `statistical_engine`, `financial_engine`, `timeseries_engine` (ARIMA/STL/Kalman/HP/GARCH/FFT), `symbolic_algebra`, rich span diagnostics |
| `xlsx6-ooxml` | `31` | `17,398` | `1,113` | Fail-Closed ZIP64 + bounded DEFLATE (`128 MiB`/`512 MiB`/`200:1`), 64-bit SWAR XML/CSV lexer (`swar_lexer`), low-memory `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML `color_transform`, bidirectional `pivot_ooxml` & `chart_ooxml` |
| `xlsx6-edit` | `52` | `37,168` | `14,059` | Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder` DX SDK, Undo/Redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, GoalSeek, LCS 3-way semantic diff/merge, collaborative CRDT ops |
| `xlsx6-formats` | `17` | `13,102` | `424` | BIFF8 `.xls` RPN codec & OLE2 writer, styled OpenDocument `.ods` & OpenFormula codec, RFC 4180 / Korean CP949 CSV codec, HTML5/GFM/LaTeX/SQL exporters, Two-Phase Simplex LP / MILP / L-BFGS-B solver, PowerQuery M-expression ETL, OLAP cube engine, Holt-Winters ETS & Monte Carlo simulation, dense linear algebra & FFT (`WorkbookFormatsExt`) |
| `xlsx6-render` | `17` | `13,911` | `1,002` | Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer (`ttf_engine`), BiDi/UAX #14/Kinsoku shaping (`ttf_shaping`), pure-Rust baseline & progressive (`SOF0`/`SOF2`) JPEG decoder (`jpeg_decode`), AA `vector_canvas`, `ooxml_drawing_io` & `chart_renderer`, worksheet `<picture>` background tiling, horizontal/vertical print pagination & tiling (`sheet_renderer`), embedded TrueType `/FontFile2` subset + chart/background XObject PDF 1.7 exporter (`pdf_subset`, `pdf_export`), `WorkbookRenderExt` |
| `xlsx6` | `1` | `64` | `5,201` | Public facade crate re-exporting core workspace types, `Send + Sync` API tests, syntax/AST-aware shrinking property tests + structured mutation fuzzer (`proptest_and_fuzz.rs`), 1,135-fixture Fail-Closed differential suite, and pure-Rust `benches/engine_benchmarks.rs` |
| `xlsx6-cli` | `1` | `582` | `490` | Standalone `xlsx6` CLI binary (`eval`, `inspect`, `render`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) with direct end-to-end integration tests |
| `xlsx6-wasm` | `3` | `2,008` | `328` | Pure-Rust `cdylib` + `rlib` WASM engine (`wasm32-unknown-unknown`, `0` imports, `22` exports): 64 MiB dynamic staging buffers, multi-session handles, zero-copy RGBA8 TrueType rendering, `host-fonts-v1` font registration (`xlsx6_register_font_bytes`), and 19/19 host office shell embed RPCs |
| **Workspace Total** | **`248` (`296` incl. tests/benches)** | **`163,869`** | **`28,703`** | **`0` external Cargo deps; max `src/` file `1,423` LOC; `0` `unsafe` blocks; `0` prod `.unwrap()`** |

<details>
<summary>Verified corpus differential (1,135 fixtures) and visual parity (30 pages)</summary>

- **External permissive corpus (`1,135 / 1,135` accounted Fail-Closed, zero silent skips)**: `tests/fixtures/external/MANIFEST.sha256.tsv` pins 1,135 real-world workbooks (`701` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx`) from permissive upstream corpora (`Apache-2.0`, `MIT OR Apache-2.0`, `BSD-3-Clause`; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)):
  - `684 / 684` valid `.xlsx`/`.xlsm`/`.xltx` decoded, recalculated, and roundtripped.
  - `399 / 399` valid legacy BIFF8 `.xls` containers decoded.
  - `26 / 26` malformed/XXE (`CVE-2014-3529`)/xmlbomb/ClusterFuzz/duplicate-ZIP/row-overflow `.xlsx` fixtures, `6 / 6` OLE2 encrypted `.xlsx` containers, and `20 / 20` malformed `.xls` fixtures rejected Fail-Closed.
  - Non-volatile formula differential parity: **`121,655 / 121,655` (`100.000%`)** with `0` unexpected `#NAME?` errors.
- **Visual parity vs headless reference spreadsheet engine (`scripts/visual_parity_calc.py`, 10 workbooks, 30 pages, `pages_match = 10/10`)**:
  - Whole page: `exact = 92.60%`, `within16 = 95.17%`, `SSIM = 0.8947`, `MAE = 4.13`.
  - Foreground-only (non-white union): `FG exact = 26.01%`, `FG within16 = 40.05%`, `FG +/-1px (symmetric) = 47.48%`, `FG MAE = 55.96`.
  - Enforced CI gates: `--strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0`.

</details>

## Development

```bash
# Clean-room, zero-3P, and safety audit
python3 scripts/cleanroom_audit.py

# Rust formatting, strict Clippy, strict Rustdoc, tests, and benchmarks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --workspace --locked
cargo bench --workspace --locked

# WASM32 check, provenance verification, Node/WASM/embed/0-LSB parity tests, and npm pack check
cargo check --workspace --target wasm32-unknown-unknown --locked
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
npm run verify:provenance
npm test
npm run pack:check
node web-demo/dev-server.mjs --check

# Headless reference engine differential oracle and visual parity gates
XLSX6_REQUIRE_SOFFICE=1 cargo test --release --workspace --locked
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 --strict-pages --min-ssim 0.85 --min-w16 94.0 --min-fg-w16 38.0 --min-fg-w16-1px 45.0
```

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)).** Verifies zero-3P `Cargo.lock` sync, MSRV `1.80.0` consistency, `cleanroom_audit.py`, `rustfmt`, `clippy -D warnings`, `rustdoc -D warnings`, multi-OS workspace tests (Linux, macOS, Windows), deterministic `wasm32-unknown-unknown` `cdylib` against committed `PROVENANCE.json`, Node 24 test suite, `npm pack --dry-run`, CSP dev server self-check, and SonarCloud LCOV coverage (`sonar-project.properties`).
- **Security ([`.github/workflows/security.yml`](.github/workflows/security.yml)).** Runs pinned Trivy filesystem/secret/misconfiguration scans (`trivy.yaml`, Fail-Closed on `CRITICAL`/`HIGH`) and pinned Semgrep SAST across Rust, TypeScript, JavaScript, GitHub Actions, and secrets (`.semgrepignore`).
- **Regression ([`.github/workflows/regression.yml`](.github/workflows/regression.yml)).** Verifies the 1,135-fixture SHA-256 manifest, runs release corpus tests with `XLSX6_REQUIRE_SOFFICE=1`, pure-Rust benchmarks, differential recalculation oracle, and enforced 30-page visual parity gates.
- **Release ([`.github/workflows/release.yml`](.github/workflows/release.yml)).** Builds 4-target native `xlsx6` CLI archives, deterministic `xlsx6-wasm` bundle and standalone `.wasm`, CycloneDX 1.5 SBOM, `SHA256SUMS.txt`, GitHub Release assets, and publishes `@aquilaxk/xlsx6-wasm` via npm OIDC Trusted Publishing with Sigstore provenance (`npm publish --provenance --access public`).
- **Governance.** See [CONTRIBUTING.md](CONTRIBUTING.md), [CHANGELOG.md](CHANGELOG.md), [CLEANROOM_CHARTER.md](CLEANROOM_CHARTER.md), and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Feedback

Found a bug or missing formula behavior? [Open an issue](https://github.com/AquilaXk/xlsx6/issues). Questions, ideas, and benchmarks go to [Discussions](https://github.com/AquilaXk/xlsx6/discussions). If `xlsx6` is useful to you, a star helps others find it.

## Sponsor

`xlsx6` is free and open source. Sponsorship supports ongoing clean-room development and CI testing: [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk).

### Supporters

Your name here — [become a sponsor](https://github.com/sponsors/AquilaXk).

## Security

Report a vulnerability privately as described in [SECURITY.md](SECURITY.md). Do not open a public issue.

## License

`xlsx6` is dual-licensed under `MIT OR Apache-2.0`. See [LICENSE](LICENSE) for full terms and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for permissive external test fixture attributions.
