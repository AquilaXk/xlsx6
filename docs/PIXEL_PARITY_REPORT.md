# xlsx6 Visual Parity & Benchmark Report

This report records verified deep corpus roundtrip & formula parity (with full preserved-part verification and a hard zero-drift formula ledger gate), 119-page headless reference visual parity leading with **Linux CI-enforced metrics** side-by-side with **macOS local metrics**, 3-layer saved & post-edit `.xlsx`/`.xlsm` reopen verification, Native CLI vs Browser WASM 0-LSB render parity, and `<= 2.0x` median-of-5 micro-benchmark regression baselines for `xlsx6`.

## 1. External Permissive Corpus Differential (`1,154 / 1,154` Pinned Fixtures)

All 1,154 real-world fixtures pinned with exact SHA-256 digests and `upstream_commit` SHAs in `tests/fixtures/external/MANIFEST.sha256.tsv` (`701` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx`, `12` `.ods`, `7` `.csv`; licenses audited in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)) are explicitly accounted for Fail-Closed, with every formula outcome exhaustively partitioned and enforced in CI via [FORMULA_PARITY_LEDGER.md](FORMULA_PARITY_LEDGER.md) and [FORMULA_PARITY_LEDGER.json](FORMULA_PARITY_LEDGER.json):

| Category | Verified Result | Enforced CI Gate |
| :--- | ---: | :--- |
| Valid `.xlsx` / `.xlsm` / `.xltx` `compare_ooxml_packages` roundtrip (`compare_preserved_parts(true)`) | **684 / 684** | `1,664,692` cells, `0` mismatches across formulas, ALL style properties, tables, geometry, views, merges, CF, AutoFilter, hyperlinks, defined names, DXFs, sheet kinds, page setup, AND byte-verified preserved OPC parts (`compare_preserved_parts(true)`) |
| Special sheet kinds & macro/template preservation | **100% preserved** | `10` chartsheets, `2` macrosheets, `9` VBA (`vbaProject.bin`), `14` `.xlsm`, `1` `.xltx` |
| Valid legacy BIFF8 `.xls` decode & `.xls -> .xlsx` roundtrip | **399 / 399** | `477,548` cells, `71,060` formulas, `8,727` merges, `5,563` column widths, `88,454` row heights |
| External OpenDocument `.ods` fixtures | **12 / 12** | `11` valid `.ods` decoded & roundtripped + `1` DoS-protection fixture Fail-Closed |
| External RFC 4180 / edge-case `.csv` fixtures | **7 / 7** | Standard, colon-delimited, headerless, quoted, Latin-1, and NUL-byte CSV decoded & roundtripped |
| Malformed / XXE / xmlbomb / duplicate-ZIP `.xlsx` Fail-Closed | **26 / 26** | Rejected cleanly with typed `OoxmlError` |
| Encrypted OLE2 `.xlsx` containers classified Fail-Closed | **6 / 6** | Classified without panic or silent corruption |
| Malformed / legacy `.xls` containers Fail-Closed | **20 / 20** | Bounded stream/sector validation |
| Genuine evaluated formula differential parity | **121,529 / 121,542 (`99.989%`)** | Hard CI ledger gate: `>= 99.95%` parity, exhaustive partition (`matched + value_mismatches (13) + eval_err_mismatches (0) + 166 excluded == 121,708 total`), zero uncounted `Err`, monotonic ratchet + zero drift vs `docs/FORMULA_PARITY_LEDGER.json` |

## 2. Visual Parity vs Headless Reference Engine (`47` Workbooks / `119` Pages)

Measured with `scripts/visual_parity_calc.py --dpi 96 --baseline docs/visual-baseline.json --strict-pages` comparing unified `PageScene` PNG rendering (`xlsx6 render`, with GSUB `liga`/`rlig` + GPOS `kern` shaping, DrawingML anchored images/shapes/textboxes, `<xdr:oneCellAnchor>` + live `<c:numRef>` + `<c:dPt>` charts, `&L`/`&C`/`&R` multi-line headers/footers, `00RRGGBB` custom indexed colors, `<col>`/`<row>`/`<cellStyleXfs>` style inheritance, DataBar `showValue="0"` suppression, and deduplicated pixel-snapped borders) and TrueType `/FontFile2` subset PDF 1.7 export (`xlsx6 pdf` -> `pdftoppm`) against a headless reference spreadsheet engine using metric-compatible open-source fonts (`Carlito` OFL 1.1 for `Calibri`, `Linux Libertine O` / `Liberation Sans Narrow` for `Aptos Narrow` & CJK `宋体`/`SimSun`, `Liberation Sans` OFL 1.1 for `Arial`).

**Linux CI-enforced metrics are presented first**, side-by-side with macOS local metrics. See [docs/QUALITY_QUEUE.md](QUALITY_QUEUE.md) for the full foreground-metric paradox analysis (`fg_px`, `fg_sparse`, `IoU` vs `IoU±1`) and the tracked worst-workbook queue.

| Metric (`47` Workbooks, `119` Pages) | Linux CI-Enforced Profile (Ubuntu 24.04 ref `24.2`) | macOS Local Profile (ref `26.x`, `tableStyleInfo`) | Enforced CI Ratchet (`regression.yml`) |
| :--- | ---: | ---: | :--- |
| Page count parity | **47 / 47 (100%)** | **47 / 47 (100%)** | `--strict-pages` (`0` mismatches allowed), `>= 100` pages |
| Whole-page `within16` | **95.41%** (`+0.13pp`) | **95.47%** (`+0.05pp`) | `>= 94.00%` |
| Whole-page 8×8 Luma `SSIM` | **0.9091** (`+0.0003`) | **0.9120** | `>= 0.8950` + per-page/wb ratchet `<= 0.025` drop |
| Foreground-only `exact` (0-LSB) | **14.77%** (`+2.63pp`) | **18.85%** (`+2.25pp`) | Monotonic baseline guard on `--write-baseline` |
| Foreground-only `within16` | **25.43%** (`+1.40pp`) | **28.59%** (`+1.02pp`) | `>= 20.00%` + per-wb ratchet `<= 4.0pp` drop |
| Foreground-only symmetric `±1px within16` | **37.98%** (`+1.52pp`) | **41.29%** (`+1.07pp`) | `>= 32.00%` + tracked per-page |
| Ink IoU (exact non-white ink overlap) | **40.99%** (`+2.62pp`) | **47.02%** (`+2.32pp`) | `>= 35.00%` + per-wb ratchet `<= 4.0pp` drop |
| Ink IoU `±1px` (1-pixel phase-tolerant overlap) | **63.34%** | **69.30%** | Reported on every page alongside `fg_px` & `fg_sparse` |
| Per-page minimum `SSIM` floor | **0.6530** | **0.6847** | `>= 0.6500` |
| Per-workbook minimum `SSIM` floor | **0.7631** | **0.7632** | `>= 0.7500` |
| Per-workbook minimum `Ink IoU` floor | **2.61%** (4.5× R2) | **3.10%** (5.3× R2) | Tracked in `docs/QUALITY_QUEUE.md` |

*Why Linux CI `Ink IoU` is lower than macOS*: Ubuntu 24.04's packaged reference engine `24.2` does not paint OOXML `tableStyleInfo` banded fills (supported in `25.x+` on macOS), creating a `~6–7pp` aggregate IoU gap on the 4 table-styled workbooks (`WithTable.xlsx`, `tableStyle.xlsx`, `TablesWithDifferentHeaders.xlsx`, `table-sample.xlsx`) even though `xlsx6` renders identical bitmaps on both platforms.

## 3. 3-Layer Saved & Post-Edit External Reopen Oracle (`scripts/verify_lo_reopen.py`)

Enforced in `.github/workflows/regression.yml` across `18` diverse `.xlsx`/`.xlsm` workbooks (`4` macro-enabled `.xlsm` with `vbaProject.bin` + `6` post-edit mutation cases using `xlsx6 eval --set`):

| Verification Layer | Verified Result | Enforced Gate |
| :--- | :--- | :--- |
| **Layer A — Clean PDF Reopen & Page Parity** | **18 / 18** (`100%` page-count parity, `0` corrupt saves) | Exact `LO(orig) == LO(reopened)` page count |
| **Layer B — `pdftotext` Preserved & Post-Edit Value Parity** | **`96.92%`** mean preserved token recall; **6 / 6** post-edit `.xlsx`/`.xlsm` show newly edited marker (`XLSX6OK`) + recalculated formula (`=42100+7900` -> `50000`) + byte-identical `vbaProject.bin` | `>= 70%` per-workbook token recall + `100%` post-edit text & formula presence |
| **Layer C — `pdftoppm` Pixel Parity (`LO(orig)` vs `LO(reopened)`)** | Mean **`SSIM = 0.9824`**, mean **`Ink IoU = 88.04%`** | `SSIM >= 0.88`, `Ink IoU >= 35.0%` per workbook |

## 4. Native CLI PNG == Browser WASM RGBA8 Parity & Self-Roundtrip Determinism

| Gate | Command / Harness | Verified Result |
| :--- | :--- | :--- |
| **Native CLI PNG == WASM RGBA8** | `npm test` (`artifacts/phase4_dx.xlsx`, 96 DPI, identical TrueType face) | **`100.000%` `0-LSB`** (`0` differing bytes across full RGBA8 framebuffer) |
| **Self-Roundtrip Visual Diff** | `xlsx6 init-sample` -> `xlsx6 eval --out` -> `xlsx6 render` -> `xlsx6 render-diff --threshold 2.0` | **`0.0000%` mismatch**, `SSIM = 1.000000`, `PSNR = 99.99 dB` |
| **PDF 1.7 Byte Reproducibility** | `xlsx6 pdf` × 2 -> `cmp -s` | **Byte-identical** (`0` differing bytes) |

## 5. Micro-Benchmarks & Tight `<= 2.0x` CI Regression Ratchet

Baseline thresholds live in `docs/bench-baseline.json` (`max_regression_factor: 2.0`, warm-up + median-of-5) and are enforced Fail-Closed on every CI run via `scripts/check_bench_regression.py`:

```bash
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
./target/release/xlsx6 bench --rows 5000 --warmup 1 --iters 5 --json > /tmp/xlsx6_bench.json
python3 scripts/check_bench_regression.py /tmp/xlsx6_bench.json docs/bench-baseline.json
cargo bench --workspace --locked
```

Reference release measurements (`rows = 5000`, `formulas_evaluated = 120`, `estimated_speedup = 419.13x`, `<= 2.0x` ceiling):
- Full recalc median: `~175–926 µs` (CI regression ceiling: `1,852 µs`)
- OOXML `.xlsx` encode (`88,933 B`) median: `~4,250–6,001 µs` (CI regression ceiling: `12,002 µs`)
- OOXML `.xlsx` decode (`88,933 B`) median: `~11,450–15,692 µs` (CI regression ceiling: `31,384 µs`)
