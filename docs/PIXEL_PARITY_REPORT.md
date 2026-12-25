# xlsx6 Visual Parity & Benchmark Report

This report records verified deep corpus roundtrip & formula parity, headless reference visual parity (with per-page and per-workbook minimum floor gates), Native CLI vs Browser WASM 0-LSB render parity, and micro-benchmark regression baselines for `xlsx6`.

## 1. External Permissive Corpus Differential (`1,135 / 1,135` Pinned Fixtures)

All 1,135 real-world workbooks pinned with exact SHA-256 digests and `upstream_commit` SHAs in `tests/fixtures/external/MANIFEST.sha256.tsv` (`701` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx`; licenses audited in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)) are accounted Fail-Closed with zero silent skips:

| Category | Verified Result | Notes |
| :--- | ---: | :--- |
| Valid `.xlsx` / `.xlsm` / `.xltx` full-grid roundtrip | **684 / 684** | `1,661,163` cells, `121,708` formulas, `809,581` styles, `48` charts, `63` pivot parts, `36` comments, `75` tables, `412` page setups, `3,699` preserved OPC parts |
| Special sheet kinds & macro/template preservation | **100% preserved** | `10` chartsheets, `2` macrosheets, `9` VBA (`vbaProject.bin`), `14` `.xlsm`, `1` `.xltx` |
| Valid legacy BIFF8 `.xls` decode & `.xls -> .xlsx` roundtrip | **399 / 399** | `477,548` cells, `71,060` formulas, `8,727` merges, `5,563` column widths, `88,454` row heights |
| Malformed / XXE / xmlbomb / duplicate-ZIP `.xlsx` Fail-Closed | **26 / 26** | Rejected cleanly with typed `OoxmlError` |
| Encrypted OLE2 `.xlsx` containers classified Fail-Closed | **6 / 6** | Classified without panic or silent corruption |
| Malformed / legacy `.xls` containers Fail-Closed | **20 / 20** | Bounded stream/sector validation |
| Genuine evaluated formula differential parity | **121,420 / 121,542 (`99.900%`)** | Enforced CI floor `>= 99.88%`, `formulas_evaluated > 0`, `0` unexpected `#NAME?`; explicit exclusions: `42` volatile, `21` external links, `3` VBA UDFs, `89` locale/stale caches |

## 2. Visual Parity vs Headless Reference Engine (`30` Pages, `10` Workbooks)

Measured with `scripts/visual_parity_calc.py --dpi 96` comparing native pure-Rust TrueType PNG rendering (`xlsx6 render`, with wired OpenType GSUB/GPOS + BiDi/UAX #14 shaping, DrawingML anchored images/shapes/textboxes, `<col>`/`<row>`/`<cellStyleXfs>` style inheritance, DataBar `showValue="0"` suppression, and 18 aligned chart kinds) and TrueType `/FontFile2` subset PDF 1.7 export (`xlsx6 pdf` -> `pdftoppm`) against a headless reference spreadsheet engine using metric-compatible open-source fonts (`Carlito` OFL 1.1 for `Calibri`, `Linux Libertine O` / `Liberation Sans Narrow` for `Aptos Narrow`, `Liberation Sans` OFL 1.1 for `Arial`).

| Metric | macOS Verified (`30` Pages) | Enforced CI Gate (`regression.yml`) |
| :--- | ---: | ---: |
| Page count parity | **10 / 10 workbooks** | `>= 9 / 10` (`--max-page-mismatches 1`) |
| Whole-page exact (`0-LSB`) | **93.90%** | — |
| Whole-page `within16` | **95.58%** | `>= 91.00%` |
| Whole-page 8×8 Luma `SSIM` | **0.8975** | `>= 0.8500` |
| Whole-page `MAE` (RGB 0–255) | **3.56** | — |
| Foreground-only `exact` | **31.40%** | `>= 18.00%` (`--min-fg-exact 18.0`) |
| Foreground-only `within16` | **42.18%** | `>= 25.00%` (`--min-fg-w16 25.0`) |
| Foreground-only symmetric `±1px within16` | **46.66%** | `>= 30.00%` (`--min-fg-w16-1px 30.0`) |
| Foreground-only `MAE` (RGB 0–255) | **52.29** | — |
| Ink IoU (non-white ink overlap) | **56.71%** | `>= 45.00%` (`--min-ink-iou 45.0`) |
| Per-page minimum `SSIM` floor | **0.6731** | `>= 0.6000` (`--min-page-ssim 0.60`) |
| Per-page minimum `within16` floor | **86.27%** | `>= 80.00%` (`--min-page-w16 80.0`) |
| Per-workbook minimum `SSIM` floor | **0.7994** | `>= 0.7200` (`--min-wb-ssim 0.72`) |

Notable template gains after wiring style inheritance and OpenType shaping:
- `yearly_calendar.xlsx`: foreground exact **`18.86% -> 66.57%`** (`+47.71pp`), Ink IoU **`86.15%`**.
- `weekly_timesheet.xlsx`: foreground exact **`55.85% -> 64.77%`** (`+8.92pp`), Ink IoU **`78.69%`**.

## 3. Native CLI PNG == Browser WASM RGBA8 Parity & Self-Roundtrip Determinism

| Gate | Command / Harness | Verified Result |
| :--- | :--- | :--- |
| **Native CLI PNG == WASM RGBA8** | `npm test` (`artifacts/phase4_dx.xlsx`, 96 DPI, identical TrueType face) | **`100.000%` `0-LSB`** (`0` differing bytes across full RGBA8 framebuffer) |
| **Self-Roundtrip Visual Diff** | `xlsx6 init-sample` -> `xlsx6 eval --out` -> `xlsx6 render` -> `xlsx6 render-diff --threshold 2.0` | **`0.0000%` mismatch**, `SSIM = 1.000000`, `PSNR = 99.99 dB` |
| **PDF 1.7 Byte Reproducibility** | `xlsx6 pdf` × 2 -> `cmp -s` | **Byte-identical** (`0` differing bytes) |

## 4. Micro-Benchmarks & CI Regression Gate

Baseline thresholds live in `docs/bench-baseline.json` and are enforced on every CI run via `scripts/check_bench_regression.py`:

```bash
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
./target/release/xlsx6 bench --rows 5000 --json > /tmp/xlsx6_bench.json
python3 scripts/check_bench_regression.py /tmp/xlsx6_bench.json docs/bench-baseline.json
cargo bench --workspace --locked
```

Reference release measurements (`rows = 5000`, `formulas_evaluated = 120`, `estimated_speedup = 419.13x`):
- Full recalc: `~325–926 µs` (CI regression ceiling: `25,000 µs`)
- OOXML `.xlsx` encode (`88,933 B`): `~6,001–7,973 µs` (CI regression ceiling: `80,000 µs`)
- OOXML `.xlsx` decode: `~15,692–18,792 µs` (CI regression ceiling: `150,000 µs`)
