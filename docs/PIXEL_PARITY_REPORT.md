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

Measured with `scripts/visual_parity_calc.py --dpi 96 --baseline docs/visual-baseline.json --strict-pages --max-dim-mismatches 1` comparing unified `PageScene` PNG rendering (`xlsx6 render`, with GSUB `liga`/`rlig` + GPOS `PairPos` Format 1 & Format 2 class kerning, RTL single-reversal shaping, DrawingML anchored images/shapes/textboxes, `<xdr:oneCellAnchor>` + live `<c:numRef>` + `<c:dPt>` charts, `&L`/`&C`/`&R` multi-line headers/footers, `<printOptions>` gridlines/headings/centering, `<tableStyleInfo>` + custom `<tableStyles>` DXF resolution, ECMA-376 omitted-`paperSize` US Letter default, `00RRGGBB` custom indexed colors, ECMA-376 §18.8.45 `cellStyleXfs` `apply*` override rules, `hair`/`dashDot` border kinds, DataBar `showValue="0"` suppression, and deduplicated pixel-snapped borders) and TrueType `/FontFile2` subset PDF 1.7 export (`xlsx6 pdf` -> `pdftoppm`) against a headless reference spreadsheet engine using metric-compatible open-source fonts (`Carlito` OFL 1.1 for `Calibri`, `Caladea` for `Cambria`, `Liberation Serif` for `Times New Roman`, `Linux Libertine O` / `Liberation Sans Narrow` for `Aptos Narrow` & CJK `宋体`/`SimSun`, `Liberation Sans` OFL 1.1 for `Arial`).

**Honest metric accounting (Wave 1)**: `scripts/visual_parity_calc.py` computes **full-pixel 64/64 8×8 Luma SSIM** (removing the prior 2×2 subsampling bias that inflated SSIM by `+0.015–0.055` on dense text/grid pages) and tracks **exact per-page canvas dimensions (`dim_match`)**, **median foreground 0-LSB exact %**, **100%-exact page count**, **zero-IoU page count**, and **aggregate PDF metrics** alongside whole-page and foreground PNG metrics. **Linux CI-enforced metrics are presented first** (measured on Ubuntu 24.04 CI run `51879311630` in full 64/64 mode), side-by-side with macOS full-pixel 64/64 local metrics. See [docs/QUALITY_QUEUE.md](QUALITY_QUEUE.md) for the full foreground-metric analysis and tracked worst-workbook queue, and [docs/policy-decisions.md](policy-decisions.md) (`PD-015`) for documented rendering & oracle trade-offs.

| Metric (`47` Workbooks, `119` Pages) | Linux CI-Enforced Profile (Ubuntu 24.04 ref `24.2`, full 64/64 SSIM) | macOS Local Profile (ref `26.x`, full 64/64 SSIM) | Enforced CI Ratchet (`regression.yml`) |
| :--- | ---: | ---: | :--- |
| Page count parity | **47 / 47 (100%)** | **47 / 47 (100%)** | `--strict-pages` (`0` mismatches allowed), `>= 100` pages |
| Exact canvas dimension parity (`ref == xlsx6`) | **118 / 119 (99.2%)** | **118 / 119 (99.2%)** *(up from `100 / 119`)* | `--max-dim-mismatches 1` (only binary `printerSettings1.bin` fixture excluded) |
| Whole-page `exact` (0-LSB) | **94.11%** (`1 / 119` pages `100%` identical — blank `empty.xlsx`) | **93.81%** (`1 / 119` pages `100%` identical — blank `empty.xlsx`) | Reported transparently beside FG-only exact |
| Whole-page `within16` | **95.66%** (`+0.25pp`) | **95.59%** (`+0.12pp`) | `>= 94.00%` |
| Whole-page 8×8 Luma `SSIM` | **0.9082** *(true full 64/64 pixels)* | **0.9045** *(true full 64/64 pixels)* | `>= 0.8900` + per-page/wb ratchet `<= 0.025` drop |
| Foreground-only `exact` (0-LSB) | **18.49%** *(median `2.12%`, `+3.72pp`)* | **21.41%** *(median `6.47%`, `+2.56pp`)* | Monotonic baseline guard on `--write-baseline` |
| Foreground-only `within16` | **29.48%** (`+4.05pp`) | **33.62%** (`+5.03pp`) | `>= 25.00%` + per-wb ratchet `<= 4.0pp` drop |
| Foreground-only symmetric `±1px within16` | **46.42%** (`+8.44pp`) | **49.49%** (`+8.20pp`) | `>= 38.00%` + tracked per-page |
| Ink IoU (exact non-white ink overlap) | **47.84%** (`+6.85pp`) | **50.69%** (`+3.67pp`) | `>= 40.00%` + per-wb ratchet `<= 4.0pp` drop |
| Ink IoU `±1px` (1-pixel phase-tolerant overlap) | **73.80%** (`+10.46pp`) | **75.73%** (`+6.43pp`) | Reported on every page alongside `fg_px` & `fg_sparse` |
| PDF aggregate (`119` pages, `xlsx6 pdf` -> `pdftoppm`) | `dims 118/119`, `w16 95.70%`, `SSIM 0.9084`, `FG exact 19.78%`, `IoU 47.65%` | `dims 118/119`, `w16 95.61%`, `SSIM 0.9041`, `FG exact 22.52%`, `IoU 50.27%` | Locked with PNG scene IR |
| Per-page minimum `SSIM` floor | **0.6448** *(full 64/64, `yearly_calendar.xlsx p1`)* | **0.6049** *(full 64/64, `GeneralFormatTests.xlsx p2`)* | `>= 0.5500` |
| Per-workbook minimum `SSIM` floor | **0.7545** *(full 64/64, `number_format_colors.xlsx`)* | **0.7542** *(full 64/64, `number_format_colors.xlsx`)* | `>= 0.7200` |
| Per-workbook minimum `Ink IoU` floor | **2.60%** *(Linux ref `24.2` `WithTable.xlsx` `tableStyleInfo` gap)* | **10.71%** (`3.45×` vs R3 `3.10%`; `0` workbooks `< 10%`) | Tracked in `docs/QUALITY_QUEUE.md` |

*Why Linux CI `Ink IoU` differs from macOS*: Ubuntu 24.04's packaged reference engine `24.2` does not paint OOXML `tableStyleInfo` banded fills (supported in `25.x+` on macOS), creating a `~6–7pp` gap on table-styled workbooks; conversely, macOS reference engine `26.x` fails to clear `cellStyleXfs` fills when a `cellXf` sets `fillId="0" applyFill="1"` (`yearly_calendar.xlsx`), whereas `xlsx6` and Ubuntu `24.2` follow ECMA-376 §18.8.45 (Linux `yearly_calendar.xlsx` jumped `IoU 33.81% -> 65.84%`, `IoU±1 44.96% -> 87.03%`, `FG exact 19.92% -> 39.98%`). Neither engine is identical to commercial desktop spreadsheet software in sub-pixel font hinting or rasterizer anti-aliasing, which bounds cross-engine foreground 0-LSB exact match (`18.49%` Linux / `21.41%` macOS mean) even when Native CLI PNG vs Browser WASM RGBA8 achieves `100.000%` 0-LSB identity.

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
