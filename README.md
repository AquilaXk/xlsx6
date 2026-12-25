# xlsx6 — Clean-Room Pure-Rust Spreadsheet Core Engine

`xlsx6` is a zero-dependency, `#![forbid(unsafe_code)]` pure-Rust spreadsheet calculation, editing, OOXML/BIFF8/ODS/PDF I/O, TrueType rendering, and analytics engine targeting native binaries and `wasm32-unknown-unknown`.

## Verified Architecture & Scale

| Crate | Prod Code LOC | Test/Example LOC | Primary Responsibilities |
|---|---:|---:|---|
| `xlsx6-grid` | `21,938` | `1,491` | `HierBitTree64` 3-level 64-bit sparse bitboards, `HierColZoneMap`, 2D STR R-Tree `RectSpatialIndex`, `EpochCacheStore`, delta-varint `SheetUndoJournal`, ECMA-376 number/date formatter, conditional formatting, AutoFilter, Unicode/CJK/Hangul/DIN 5007 `locale_collation` |
| `xlsx6-formula` | `51,487` | `3,005` | 508 synchronized Excel functions (6 locales), Dynamic Arrays & `#SPILL!`, 64-bit packed `PackedOp` bytecode VM + `DirtyBitboardPropagator`, open-addressed `RobinHoodLookupIndex`, trade-off-aware `CalcQueryOptimizer` (`CostModel` + `EXPLAIN`), `Matrix2D`/SVD/`GROUPBY`/`PIVOTBY`, `statistical_engine`, `financial_engine`, `timeseries_engine` (ARIMA/STL/Kalman/HP/GARCH/FFT), `symbolic_algebra` (exact AST differentiation, intervals, SI units), rich span diagnostics |
| `xlsx6-ooxml` | `15,529` | `577` | Fail-Closed ZIP64 + bounded DEFLATE (`128 MiB`/`512 MiB`/`200:1`), 64-bit SWAR XML/CSV lexer (`swar_lexer`), low-memory `StreamingSheetReader`/`Writer`, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, FIPS-197 AES-128/192/256-CBC), DrawingML `color_transform`, bidirectional `pivot_ooxml` & `chart_ooxml` |
| `xlsx6-edit` | `57,124` | `17,055` | Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder` DX SDK, pure-Rust TrueType SFNT/TTC rasterizer (`ttf_engine`) + BiDi/UAX #14/Kinsoku shaping (`ttf_shaping`) + AA `vector_canvas`, OOXML chart & DrawingML rasterizers, `SheetPageRenderer`, embedded `/FontFile2` subset PDF 1.7 exporter, BIFF8 `.xls` RPN formula codec & OLE2 writer, styled OpenFormula `.ods` codec, Two-Phase Simplex LP / Branch-and-Bound MILP / L-BFGS-B solver, Power Query M expressions, OLAP bitset PivotTables, LCS semantic 3-way workbook diff/merge, HTML5/GFM/LaTeX/SQL exporters, `xlsx6` CLI, and `xlsx6_wasm_bridge` |
| **Workspace Total** | **`146,078`** | **`22,128`** | **`125,061` genuine algorithmic prod code LOC** (excluding `11,984` static catalog tables and `9,033` JSON/wire bridge serialization); `197` `.rs` files (`182,415` raw lines) |

### Hard Guarantees (Enforced in CI & `scripts/cleanroom_audit.py`)
- **Zero external crate dependencies**: `Cargo.lock` contains workspace crates only (`0` third-party crates).
- **100% safe Rust**: `#![forbid(unsafe_code)]` on all 4 crates (`0` `unsafe` blocks, `0` non-test `.unwrap()` calls).
- **Zero warnings**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `RUSTFLAGS="-D warnings" cargo test --workspace --locked` (`521 passed; 0 failed` across `45` test suites).
- **Fail-Closed security**: ZIP bomb/ratio ceilings, path-traversal & duplicate-entry rejection, XML depth caps, and `<!DOCTYPE`/`<!ENTITY` XXE blocking across OOXML, ODS, and streaming SAX paths.
- **License**: `MIT OR Apache-2.0` (see [`LICENSE`](LICENSE) and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)).

## External Permissive Corpus & Differential Verification (`PD-414`)

`tests/fixtures/external/` vendors **404 unique real-world `.xlsx`/`.xlsm`/`.xls` workbooks** under permissive licenses (`335` MIT/Apache-2.0, `9` BSD-3-Clause, `60` Apache-2.0) verified by SHA-256 and byte length in [`tests/fixtures/external/MANIFEST.sha256.tsv`](tests/fixtures/external/MANIFEST.sha256.tsv):

- **All 404 fixtures verified**: `385` OOXML `.xlsx`/`.xlsm` decoded, `15` legacy BIFF8 `.xls` parsed, `3` OLE2 encrypted containers classified Fail-Closed, `1` intentionally malformed OOXML fixture (`49609.xlsx`) rejected Fail-Closed.
- **Formula differential parity**: **`93,299 / 93,380` (`99.91%`)** evaluated formulas match cached spreadsheet values (`93,138 / 93,380` = `99.74%` under strict `1e-9` tolerance; **`#NAME? = 0`**). Remaining deltas are volatile date/random functions (`TODAY()`, `RANDARRAY()`) and minor floating-point tail tolerances (`~1e-7` on Bessel series).
- **Headless LibreOffice Calc oracle (`scripts/oracle_verify.py`)**: strips all cached `<v>` values, recalculates fresh in headless LibreOffice Calc, and verifies `65 / 65` formula cells match (`max numeric delta = 9.004e-11`).

## TrueType Vector Rendering, PDF 1.7 & Honest Visual Parity vs LibreOffice Calc

`xlsx6` renders worksheets directly to anti-aliased RGBA/PNG and embedded TrueType `/FontFile2` subset PDF 1.7 using its own pure-Rust SFNT parser, 8x vertical supersampled analytic scanline rasterizer, Calc-calibrated column/row print geometry, shared border conflict resolution, conditional formatting DataBars/IconSets, sparklines, and embedded OOXML charts.

Honest external visual parity measured by zero-pip [`scripts/visual_parity_calc.py`](scripts/visual_parity_calc.py) against headless LibreOffice Calc (`soffice --headless --calc --convert-to pdf` + `pdftoppm -r 96`) reporting both **whole-page** and **foreground-only (non-white union)** metrics:

| Workbook / Page | Format | Whole `exact` | Whole `within16` | Whole MAE | SSIM | FG Area | FG `exact` | FG `within16` |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `phase4_dx.xlsx` P1 | PNG | `92.21%` | `93.58%` | `6.83` | `0.8544` | `26.1%` | `70.39%` | `75.41%` |
| `phase4_dx.xlsx` P2 | PNG | `97.06%` | `97.67%` | `2.51` | `0.9590` | `7.2%` | `59.87%` | `67.78%` |
| `phase4_dx.xlsx` P3 | PNG | `93.73%` | `95.14%` | `4.98` | `0.8860` | `19.4%` | `68.03%` | `75.00%` |
| `phase4_dx.xlsx` P1 | PDF 1.7 | `91.97%` | `92.74%` | `7.99` | `0.8311` | `26.1%` | `69.51%` | `72.23%` |
| `phase4_dx.xlsx` P2 | PDF 1.7 | `97.04%` | `97.28%` | `2.76` | `0.9414` | `7.2%` | `59.75%` | `62.46%` |
| `phase4_dx.xlsx` P3 | PDF 1.7 | `93.94%` | `94.73%` | `5.30` | `0.8766` | `19.4%` | `69.00%` | `72.81%` |
| `Book1.xlsx` P1 (Charts) | PNG | `67.91%` | `80.71%` | `14.89` | `0.8938` | `36.6%` | `12.34%` | `47.32%` |
| `Book1.xlsx` P1 (Charts) | PDF 1.7 | `70.03%` | `85.27%` | `11.59` | `0.9283` | `30.2%` | `0.77%` | `51.19%` |

## Cost-Based Query Optimizer & Bit-Level Performance

- **Hierarchical 64-bit Bitboards (`HierBitTree64` + `HierColZoneMap`)**: 3-level radix-64 sparse row traversal using `trailing_zeros()`/`count_ones()` and 64-row / 4096-row zone-map aggregates.
- **Trade-Off-Aware `CalcQueryOptimizer`**: balances index build cost, query amortization, and memory budget (`CostModel`) to choose between `BitsetSequentialScan`, `RobinHoodHashLookup`, `ZoneMapPushdown`, `CseSharedNode`, and `BytecodeVmEval`, inspectable via `explain_calc_plan()`.
- **Measured Benchmark (`xlsx6 bench --rows 5000`)**: `recalc = 177 us` (`120` formulas, `19` CSE hits, `78` zone-map fast stripes, `1` Robin-Hood index build, `100` O(1) probes, estimated `419.1x` speedup over naive sequential scans).

## CLI, Rust SDK & WebAssembly Studio

```bash
# Build the zero-dependency CLI binary
cargo build --release -p xlsx6-edit --bin xlsx6 --locked

# Evaluate, inspect, explain cost plan, render PNG/PDF, and benchmark
./target/release/xlsx6 eval artifacts/phase4_dx.xlsx --cell "P&L!E15"
./target/release/xlsx6 explain-plan artifacts/phase4_dx.xlsx
./target/release/xlsx6 render artifacts/phase4_dx.xlsx --out-dir ./out_png --dpi 144
./target/release/xlsx6 pdf artifacts/phase4_dx.xlsx --out ./out.pdf
./target/release/xlsx6 verify-corpus
./target/release/xlsx6 bench --rows 5000

# Verify clean-room audit, LibreOffice Calc differential oracle, visual parity, and WASM Studio
python3 scripts/cleanroom_audit.py
python3 scripts/oracle_verify.py artifacts/phase4_dx.xlsx
python3 scripts/visual_parity_calc.py --dpi 96 artifacts/phase4_dx.xlsx
node web-demo/verify_wasm_runtime.mjs
```

### Fluent Rust Builder Example

```rust
use xlsx6_edit::{RenderOptions, WorkbookBuilder};
use xlsx6_grid::Style;

let mut wb = WorkbookBuilder::new("Summary")
    .header_row(1, &["Item", "Qty", "Unit Price", "Total"])
    .set("A2", "Widget").set("B2", 12.0).set("C2", 24.50).formula("D2", "=B2*C2")
    .style_cell("A1:D1", Style::new().bold().fill("#1F4E78").color("#FFFFFF"))
    .build()?;
wb.recalculate_all();
let pdf_bytes = wb.to_pdf_bytes(&RenderOptions::default())?;
```

## CI / Regression / Release Workflows

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml): `rustfmt`, `clippy -D warnings`, `cleanroom_audit.py`, full workspace tests on Linux & macOS, `wasm32-unknown-unknown` build + runtime verification.
- [`.github/workflows/regression.yml`](.github/workflows/regression.yml): 404-fixture external corpus differential verification, headless LibreOffice Calc recalculation oracle, and 96 DPI PNG/PDF visual parity report upload.
- [`.github/workflows/release.yml`](.github/workflows/release.yml): tag-triggered (`v*`) cross-platform binary + WASM bundle + `SHA256SUMS` GitHub Release publishing.
