<p align="center">
  <img src="assets/xlsx6-logo.svg" width="80" alt="xlsx6">
</p>

<h1 align="center">xlsx6</h1>

<p align="center">
  Zero-dependency pure-Rust spreadsheet calculation, editing, codec, and TrueType rendering engine for native binaries and WebAssembly.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/xlsx6/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/xlsx6/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/xlsx6/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/xlsx6?include_prereleases&style=flat-square"></a>
  <a href="https://crates.io/crates/xlsx6"><img alt="crates.io" src="https://img.shields.io/crates/v/xlsx6?style=flat-square"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#quick-start"><b>Quick start</b></a> ·
  <a href="#api--cli"><b>API &amp; CLI</b></a> ·
  <a href="#benchmarks--visual-parity"><b>Benchmarks</b></a> ·
  <a href="#architecture"><b>Architecture</b></a> ·
  <a href="#documentation"><b>Docs</b></a> ·
  <b>English</b> | <a href="README.ko.md">한국어</a>
</p>

`xlsx6` is a 9-crate, `#![forbid(unsafe_code)]`, zero-external-dependency pure-Rust spreadsheet engine targeting Rust library crates (`xlsx6`), standalone native binaries (`xlsx6` CLI), and local `wasm32-unknown-unknown` browser integration (`web-demo/`).

## Highlights

- **Zero external Cargo dependencies and 100% safe Rust.** `Cargo.lock` holds only the 9 workspace crates (`0` third-party crates), `0` `unsafe` blocks across the workspace, `0` non-test `.unwrap()` calls, `0` legacy `mod.rs` files, and `0` file-level `#![allow(clippy::...)]` suppressions in `src/`.
- **508 synchronized spreadsheet functions across 6 locales.** Supports `en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, and `es-ES`, Dynamic Arrays with `#SPILL!`, a 64-bit packed bytecode VM with dirty-bitboard propagation, `RobinHoodLookupIndex`, a cost-based query optimizer (`EXPLAIN`), matrix/SVD/`GROUPBY`/`PIVOTBY`, statistical, financial, time-series, and symbolic algebra engines.
- **Multi-format codecs and analytics.** Reads and writes ECMA-376 OOXML (`.xlsx`/`.xlsm`/`.xltx`), legacy BIFF8 (`.xls`), OpenDocument (`.ods`/OpenFormula), RFC 4180 and Korean CP949 CSV, HTML5/GFM/LaTeX/SQL, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-CBC), PivotTables, AutoFilter, Data Validation, GoalSeek, LP/MILP/L-BFGS-B optimization, ETL, OLAP cubes, and collaborative CRDT ops.
- **Pure-Rust TrueType rendering, unified `PageScene` IR across PNG, SVG, and PDF 1.7.** Built-in SFNT/TTC parser, 8x supersampled analytic rasterizer, bundled OFL 1.1 metric-compatible fonts (`assets/fonts/Carlito-*.ttf`) with automatic Linux/macOS/Windows discovery, OpenType GSUB/GPOS kerning + BiDi/UAX #14/Kinsoku shaping wired directly into layout, DrawingML anchored images/shapes/textboxes, baseline and progressive (`SOF0`/`SOF2`) JPEG decoding, 18 aligned chart kinds and sparklines rendered identically across PNG, SVG, and byte-deterministic TrueType `/FontFile2` subset PDF 1.7 export.
- **Fail-Closed untrusted input security & deep corpus verification.** Enforces ZIP64 entry counts, uncompressed size caps (`128 MiB` per entry, `512 MiB` per archive), `200:1` compression ratio ceilings, path-traversal and duplicate-entry rejection, XML nesting limits, and `<!DOCTYPE`/`<!ENTITY` XXE blocking. Verified Fail-Closed across **1,154 pinned real-world fixtures** (`684/684` OOXML full-package `compare_ooxml_packages` roundtrip with `compare_preserved_parts(true)` over `1,664,692` cells with `0` mismatches, `399/399` BIFF8 `.xls` decode & roundtrip, `12` `.ods`, `7` `.csv`, `52/52` malformed/encrypted rejected) with **121,529 / 121,542 (`99.989%`)** genuine evaluated formula parity (`13` mismatches, `0` `eval_err_mismatches`, hard zero-drift CI ledger gate) itemized transparently in [docs/FORMULA_PARITY_LEDGER.md](docs/FORMULA_PARITY_LEDGER.md), backed by a seeded `fuzz/` libFuzzer suite (`7` targets, `28` minimized seeds).
- **Deterministic WebAssembly runtime & local Studio (`web-demo/`).** Zero-import `wasm32-unknown-unknown` `cdylib` (`23` exports, `64 MiB` staging buffers, `--remap-path-prefix`, SHA-256 `PROVENANCE.json`), `createSample()` multi-sheet starter, React/Vue/Web Component/WebGPU adapters, 19/19 host office shell `MessagePort` embed RPCs with `host-fonts-v1`, and verified **100.000% `0-LSB`** Native CLI PNG == Browser WASM RGBA8 render parity.

## Supported Formats & Outputs

| Format / Output | Read | Write | Render | Notes / Standards |
| :--- | :---: | :---: | :---: | :--- |
| **OOXML** (`.xlsx`, `.xlsm`, `.xltx`) | Yes | Yes | Yes | ECMA-376 SpreadsheetML, ZIP64/OPC, unknown-part passthrough, streaming SAX, Agile Encryption |
| **BIFF8** (`.xls`) | Yes | Yes | Yes | Pure-Rust OLE2 Compound Binary container & BIFF8 RPN formula codec |
| **OpenDocument** (`.ods`) | Yes | Yes | Yes | ODF 1.3 Spreadsheet & OpenFormula serialization with styles and formulas |
| **CSV / TSV** (`.csv`) | Yes | Yes | Yes | RFC 4180 UTF-8 and Korean CP949 encoding/decoding |
| **PNG** (`.png`) | Yes | Yes | Yes | 8x supersampled pure-Rust TrueType rasterizer, charts, CF DataBars/IconSets, `render-diff` |
| **SVG** (`.svg`) | — | Yes | Yes | Print-page SVG export (`export-svg`) with gridlines, headings, and clipping paths |
| **PDF 1.7** (`.pdf`) | — | Yes | Yes | Byte-deterministic vector PDF 1.7 with TrueType `/FontFile2` subsetting and `/ToUnicode` CMap |
| **HTML5 / Markdown / LaTeX / SQL** | — | Yes | — | Styled HTML5 tables, GitHub Flavored Markdown, LaTeX tabular, and SQL `INSERT` export |

## Quick start

Requirements: Rust `1.80+` for native crates and CLI, and Node.js `24+` for the local `web-demo/` WebAssembly Studio and embed tests.

### CLI binary

```bash
git clone https://github.com/AquilaXk/xlsx6.git
cd xlsx6
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

# Generate a rich multi-sheet sample workbook, validate, recalculate, render PNG/SVG/PDF, and diff
./target/release/xlsx6 init-sample -o sample.xlsx
./target/release/xlsx6 validate sample.xlsx --json
./target/release/xlsx6 eval sample.xlsx --cell "Q4_Summary!C6" --out roundtrip.xlsx
./target/release/xlsx6 render sample.xlsx --out-dir ./out_png --dpi 96
./target/release/xlsx6 export-svg sample.xlsx --out-dir ./out_svg --gridlines
./target/release/xlsx6 pdf sample.xlsx --out ./sample.pdf
./target/release/xlsx6 explain-plan sample.xlsx --json
./target/release/xlsx6 bench --rows 5000 --json
```

### Rust library & local Studio

Add `xlsx6` to your Rust project via `Cargo.toml` (optional `formats` and `render` Cargo features are enabled by default and can be toggled via `default-features = false` for a lean core grid/formula/OOXML/edit build):

```toml
[dependencies]
xlsx6 = "0.3"
# Or minimal core without legacy formats / TrueType renderer:
# xlsx6 = { version = "0.3", default-features = false }
```

Run the 4 included runnable examples:

```bash
cargo run --release --locked -p xlsx6 --example quickstart_financial_model
cargo run --release --locked -p xlsx6 --example ooxml_roundtrip_and_diff
cargo run --release --locked -p xlsx6 --example render_png_svg_pdf
cargo run --release --locked -p xlsx6 --example formats_ods_csv_xls
```

To run the CSP-hardened local WebAssembly Studio from this repository:

```bash
npm run dev            # http://127.0.0.1:4176 (CSP + COOP/COEP)
```

## API & CLI

### Rust facade crate (`xlsx6`)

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

### Local WebAssembly Studio & Embed Bridge (`web-demo/`)

[`web-demo/`](web-demo/README.md) bundles the compiled `xlsx6-wasm` `cdylib` (`0` imports, `23` exports, `0` host-path leaks) with 9 private pure-ESM/asset exports, TypeScript declarations, framework adapters (`react`, `vue`, `web-component`, `webgpu`), and the 19/19 host office shell `MessagePort` embed bridge (`host-fonts-v1`, `document-change-events-v1`, `readParagraphRange`, `applyCopilotEdits`).

```ts
import fs from 'node:fs';
import { loadXlsx6Wasm } from './web-demo/dist/index.js';

const engine = await loadXlsx6Wasm();
const session = engine.createSample();

session.registerFontBytes(fs.readFileSync('assets/fonts/Carlito-Regular.ttf'));
session.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '2420' });
session.recalculate();

const page = session.renderPageRgba(0, 0, 96, { copy: true });
const exported = session.exportPdf();
fs.writeFileSync('out.pdf', exported.binary);
console.log(`Rendered ${page.width}x${page.height} RGBA8 and ${exported.binary.byteLength}B PDF`);

session.destroy();
```

<details>
<summary>All 12 CLI subcommands &amp; 9 local WebAssembly Studio exports</summary>

| CLI Subcommand | Purpose |
| :--- | :--- |
| `xlsx6 init-sample -o <out.xlsx>` | Emit a rich multi-sheet sample workbook (formulas, styles, borders, chart, conditional formatting) |
| `xlsx6 validate <in.xlsx> [--json]` | Fail-Closed OOXML structural, formula diagnostic, and evaluation validator (exit `2` on failure) |
| `xlsx6 eval <in.xlsx> [--set [Sheet!]A1=VAL ...] [--cell Ref] [--out out.xlsx]` | Optional cell/formula edits, full dependency-DAG recalculation, cell query, and `.xlsx`/`.xlsm` save |
| `xlsx6 inspect <in.xlsx>` | Report sheets, populated cells, merges, CF blocks, extents, charts, and diagnostics |
| `xlsx6 render <in.xlsx> --out-dir <dir>` | Render print pages to anti-aliased TrueType PNGs (`--dpi`, `--sheet`, `--font`, `--strict-font`) |
| `xlsx6 export-svg <in.xlsx> (--out-dir <dir> \| -o <file.svg>)` | Export worksheet print pages as standalone SVG documents |
| `xlsx6 render-diff <a.png> <b.png> [--threshold <pct>] [--diff-out <out.png>]` | Pure-Rust PNG pixel diff reporting JSON (`mismatch_percent`, `mae`, `rmse`, `psnr`, `ssim_approx`; exit `2` if over threshold) |
| `xlsx6 pdf <in.xlsx> --out <out.pdf>` | Export byte-deterministic PDF 1.7 with embedded TrueType `/FontFile2` subsets |
| `xlsx6 diff-calc <a.xlsx> <b.xlsx>` | Structural and calculated-value diff between two `.xlsx` files |
| `xlsx6 verify-corpus [--manifest <tsv>]` | Verify SHA-256 fixture manifest and formula differential parity |
| `xlsx6 explain-plan <in.xlsx> [--json]` | Inspect cost-based formula query optimizer execution plan |
| `xlsx6 bench [--rows 5000] [--json]` | Run recalculation and OOXML codec micro-benchmarks (text or JSON) |

- **Local WebAssembly module exports (`web-demo/package.json`):** `.`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/web-component`, `./adapters/webgpu`, `./wasm`, `./provenance`.

</details>

## Benchmarks & Visual Parity

Full tables and methodology are documented in [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) and [docs/FEATURE_COVERAGE_MATRIX.md](docs/FEATURE_COVERAGE_MATRIX.md):

| Verification Suite | Verified Result | Enforced Gate |
| :--- | :--- | :--- |
| **External Permissive Corpus (`1,154` pinned fixtures)** | **684/684** `.xlsx`/`.xlsm`/`.xltx` full `compare_ooxml_packages` roundtrip with `compare_preserved_parts(true)` (`1,664,692` cells, `0` mismatches), **399/399** `.xls` (`477,548` cells, `71,060` formulas), **12** `.ods` + **7** `.csv`, **52/52** malformed/encrypted Fail-Closed; **121,529 / 121,542 (`99.989%`)** genuine evaluated formula parity (`13` mismatches, `0` `eval_err_mismatches`, [Formula Parity Ledger](docs/FORMULA_PARITY_LEDGER.md)) | `>= 99.95%` parity, exhaustive partition (`121,708` total, `0` uncounted `Err`), monotonic ratchet + zero drift vs `docs/FORMULA_PARITY_LEDGER.json`, `0` unexpected `#NAME?` |
| **Headless Reference Visual Parity (`47` workbooks, `119` pages)** | **Linux CI-enforced**: `pages = 47/47`, `within16 = 95.41%`, `SSIM = 0.9091`, `fg_w16 = 25.43%`, `fg_±1px = 37.98%`, `Ink IoU = 40.99%` (`IoU±1 = 63.34%`), `min_page_ssim = 0.6530`. **macOS local**: `pages = 47/47`, `within16 = 95.47%`, `SSIM = 0.9120`, `fg_w16 = 28.59%`, `fg_±1px = 41.29%`, `Ink IoU = 47.02%` (`IoU±1 = 69.30%`), `min_page_ssim = 0.6847` ([Quality Queue](docs/QUALITY_QUEUE.md)) | `regression.yml`: `--strict-pages` (`47/47`), `>= 100` pages, `SSIM >= 0.895`, `w16 >= 94%`, `fg_w16 >= 20%`, `Ink IoU >= 35%`, per-page/wb baseline ratchet (`max_ssim_drop <= 0.025`, `max_fg/iou_drop <= 4.0pp`), monotonic `--write-baseline` guard |
| **3-Layer External Reopen & Post-Edit Oracle** | **18 / 18** saved `.xlsx`/`.xlsm` (`4` `.xlsm`, `6/6` post-edit with `xlsx6 eval --set`): `100%` page parity, `96.92%` mean `pdftotext` recall, `100%` post-edit marker/formula + byte-identical `vbaProject.bin`, mean `SSIM = 0.9824`, mean `Ink IoU = 88.04%` | `scripts/verify_lo_reopen.py` in `regression.yml` (`text_recall >= 70%`, `SSIM >= 0.88`, `Ink IoU >= 35%`, `100%` page & post-edit parity) |
| **Native CLI PNG == Browser WASM RGBA8** | **`100.000%` `0-LSB`** (`0` differing bytes across full RGBA8 framebuffer) | Enforced in `npm test` |
| **Self-Roundtrip Visual, Coverage, SemVer & Bench Ratchet** | `render-diff`: **`0.0000%`** (`SSIM = 1.000000`); `pdf` × 2 byte-identical; trimmed public API (`4,027` items); `bench --rows 5000` (warm-up + median-of-5): `recalc ~0.18–0.93 ms`, `speedup = 419.13x` | Enforced in `ci.yml` (`<= 2.0%` diff, `>= 55%` line coverage, non-bypass `run_semver_checks.sh`, `<= 2.0x` bench ratchet) |

## Architecture

`xlsx6` is split into 9 layered crates with strict downward dependencies. Every crate enforces `#![forbid(unsafe_code)]` (`xlsx6-wasm` uses `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` with `0` `unsafe` blocks), inherits `[lints] workspace = true` and MSRV `1.80`, implements `Display + std::error::Error` on 100% of public error types, marks extensible public error enums `#[non_exhaustive]`, and builds with `RUSTDOCFLAGS="-D warnings"`.

<details>
<summary>Repository layout &amp; crate breakdown</summary>

```
xlsx6/
├── assets/                  # Custom SVG logo and bundled OFL 1.1 Carlito TrueType fonts
├── crates/
│   ├── xlsx6-grid/          # Sparse 64-bit bitboards, STR R-Tree, undo journal, number/date format, collation
│   ├── xlsx6-formula/       # 508 formulas (6 locales), Dynamic Arrays, bytecode VM, cost optimizer, analytics
│   ├── xlsx6-ooxml/         # Fail-Closed ZIP64/DEFLATE, SWAR XML/CSV lexer, streaming SAX, Agile Encryption
│   ├── xlsx6-edit/          # WorkbookEngine, WorkbookBuilder, action bus, PivotTables, GoalSeek, 3-way diff, CRDT
│   ├── xlsx6-formats/       # BIFF8 .xls, OpenDocument .ods, CSV/CP949, HTML/LaTeX/SQL, LP/MILP, ETL, OLAP
│   ├── xlsx6-render/        # Pure-Rust SFNT/TTC parser, 8x rasterizer, JPEG decoder, charts, SVG, PDF 1.7 subsetting
│   ├── xlsx6/               # Public facade crate, doctests, property/fuzz tests, 1,154-fixture corpus suite, benchmarks
│   ├── xlsx6-cli/           # Standalone zero-dependency xlsx6 CLI binary (12 subcommands) and integration tests
│   └── xlsx6-wasm/          # Deterministic wasm32-unknown-unknown cdylib (0 imports, 23 exports)
├── docs/                    # Architecture spec, pixel parity report, and policy decisions
├── web-demo/                # Local WebAssembly Studio (9 private exports), embed bridge, adapters, Studio UI, PROVENANCE.json
├── scripts/                 # build_all.sh, hygiene_audit.py, oracle_verify.py, visual_parity_calc.py
├── tests/fixtures/external/ # 1,154 SHA-256 verified permissive-licensed external spreadsheet fixtures
├── artifacts/               # Showcase workbooks used in CLI, oracle, and 0-LSB parity checks
└── .github/workflows/       # Pinned-SHA CI, Security (Trivy/Semgrep), Regression & Visual Parity, GitHub Releases
```

| Crate | Primary Responsibilities |
| :--- | :--- |
| `xlsx6-grid` | `HierBitTree64` 3-level 64-bit sparse bitboards, `HierColZoneMap`, 2D STR R-Tree `RectSpatialIndex`, `EpochCacheStore`, delta-varint `SheetUndoJournal`, ECMA-376 number/date formatter, conditional formatting, AutoFilter, Unicode/CJK/Hangul/DIN 5007 `locale_collation` |
| `xlsx6-formula` | 508 synchronized spreadsheet functions across 6 locales, Dynamic Arrays & `#SPILL!`, 64-bit packed `PackedOp` bytecode VM + `DirtyBitboardPropagator`, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer`, `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, statistical, financial, time-series (ARIMA/STL/Kalman/HP/GARCH/FFT), symbolic algebra |
| `xlsx6-ooxml` | Fail-Closed ZIP64 + bounded DEFLATE (`128 MiB`/`512 MiB`/`200:1`), 64-bit SWAR XML/CSV lexer, low-memory `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML color transforms, bidirectional PivotTable & chart OOXML codecs |
| `xlsx6-edit` | Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder` DX SDK, Undo/Redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, GoalSeek, LCS 3-way semantic diff/merge, collaborative CRDT ops |
| `xlsx6-formats` | BIFF8 `.xls` RPN codec & OLE2 writer, styled OpenDocument `.ods` & OpenFormula codec, RFC 4180 / Korean CP949 CSV codec, HTML5/GFM/LaTeX/SQL exporters, Two-Phase Simplex LP / MILP / L-BFGS-B solver, PowerQuery M ETL, OLAP cube engine, Holt-Winters ETS & Monte Carlo, dense linear algebra |
| `xlsx6-render` | Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer, bundled OFL Carlito + Linux/macOS/Windows font discovery, BiDi/UAX #14/Kinsoku shaping, baseline & progressive JPEG decoder, AA vector canvas & charts, SVG print bundle, horizontal/vertical print pagination, TrueType `/FontFile2` subset PDF 1.7 exporter |
| `xlsx6` | Unified public facade crate with executable doctests, `Send + Sync` API tests, AST-aware property tests + structured mutation fuzzer, 1,154-fixture Fail-Closed differential suite, and pure-Rust benchmarks |
| `xlsx6-cli` | Standalone 12-subcommand `xlsx6` CLI binary with direct end-to-end integration tests |
| `xlsx6-wasm` | Pure-Rust `cdylib` + `rlib` WASM engine (`0` imports, `23` exports): 64 MiB dynamic staging buffers, multi-session handles, `createSample()`, zero-copy RGBA8 rendering, `host-fonts-v1`, and 19/19 host office shell embed RPCs |

</details>

## Development

Run the full local build and verification pipeline:

```bash
./scripts/build_all.sh
```

Or run individual checks:

```bash
# Structural hygiene, zero-3P, and safety audit
python3 scripts/hygiene_audit.py

# Rust formatting, strict Clippy, strict Rustdoc, all-target tests, doctests, and benchmarks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --workspace --all-targets --locked
cargo test --workspace --doc --locked
cargo bench --workspace --locked

# WASM32 check, provenance verification, Node/WASM/embed/0-LSB parity tests, and dev-server self-check
cargo check --workspace --target wasm32-unknown-unknown --locked
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
npm run verify:provenance
npm test
node web-demo/dev-server.mjs --check

# Headless reference engine differential oracle and visual parity gates
XLSX6_REQUIRE_SOFFICE=1 cargo test --release --workspace --locked
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 --baseline docs/visual-baseline.json --strict-pages --min-pages 100 --min-ssim 0.895 --min-w16 94.0 --min-fg-w16 20.0 --min-fg-w16-1px 32.0 --min-ink-iou 35.0 --min-page-ssim 0.65 --min-wb-ssim 0.75
python3 scripts/verify_lo_reopen.py --cli ./target/release/xlsx6 --out-json target/lo_reopen_report.json
```

## Documentation

- [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md) — Layered workspace specification, security bounds, and quality gates
- [docs/FEATURE_COVERAGE_MATRIX.md](docs/FEATURE_COVERAGE_MATRIX.md) — Feature × Sample coverage matrix validated by automated tests
- [docs/FORMULA_PARITY_LEDGER.md](docs/FORMULA_PARITY_LEDGER.md) — Transparent formula-by-formula parity, exclusion, and mismatch ledger ([JSON](docs/FORMULA_PARITY_LEDGER.json))
- [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) — 1,154-fixture corpus differential, Linux CI + macOS 119-page visual parity ratchet, 3-layer reopen oracle, and 0-LSB benchmarks
- [docs/QUALITY_QUEUE.md](docs/QUALITY_QUEUE.md) — Tracked worst-workbook visual quality queue and foreground metric paradox analysis
- [docs/policy-decisions.md](docs/policy-decisions.md) — Durable engineering, font, CI, and packaging decisions
- [web-demo/README.md](web-demo/README.md) — Local WebAssembly Studio (`xlsx6-web-demo`), 9 module exports, and embed bridge guide
- [CHANGELOG.md](CHANGELOG.md) — Release history
- [CONTRIBUTING.md](CONTRIBUTING.md) — Contribution workflow and verification checklist
- [SECURITY.md](SECURITY.md) — Security hardening scope and private vulnerability disclosure
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — Bundled OFL 1.1 fonts and permissive external fixture attributions

## Feedback

Found a bug or missing formula behavior? [Open an issue](https://github.com/AquilaXk/xlsx6/issues/new/choose). Questions, ideas, and benchmarks go to [Discussions](https://github.com/AquilaXk/xlsx6/discussions). If `xlsx6` is useful to you, a star helps others find it.

## Sponsor

`xlsx6` is free and open source. Sponsorship supports ongoing engine development and CI testing: [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk).

### Supporters

Your name here — [become a sponsor](https://github.com/sponsors/AquilaXk).

## Security

Report a vulnerability privately as described in [SECURITY.md](SECURITY.md). Do not open a public issue.

## License

`xlsx6` is dual-licensed under `MIT OR Apache-2.0`. See [LICENSE](LICENSE) for full terms and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for bundled OFL font and permissive external test fixture attributions.
