# xlsx6 Visual Parity & Benchmark Report

This report records verified deep corpus roundtrip & formula parity, 119-page headless reference visual parity with per-page/per-workbook regression ratchets, saved `.xlsx`/`.xlsm` reopen verification, Native CLI vs Browser WASM 0-LSB render parity, and `<= 2.0x` median-of-5 micro-benchmark regression baselines for `xlsx6`.

## 1. External Permissive Corpus Differential (`1,154 / 1,154` Pinned Fixtures)

All 1,154 real-world fixtures pinned with exact SHA-256 digests and `upstream_commit` SHAs in `tests/fixtures/external/MANIFEST.sha256.tsv` (`701` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx`, `12` `.ods`, `7` `.csv`; licenses audited in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)) are explicitly accounted for Fail-Closed, with formula exclusions and remaining mismatches itemized in [FORMULA_PARITY_LEDGER.md](FORMULA_PARITY_LEDGER.md):

| Category | Verified Result | Notes |
| :--- | ---: | :--- |
| Valid `.xlsx` / `.xlsm` / `.xltx` `compare_ooxml_packages` roundtrip | **684 / 684** | `1,664,692` cells, `0` mismatches across formulas, ALL style properties, tables, geometry, views, merges, CF, AutoFilter, hyperlinks, defined names, DXFs, sheet kinds, page setup, and `3,699` preserved OPC parts |
| Special sheet kinds & macro/template preservation | **100% preserved** | `10` chartsheets, `2` macrosheets, `9` VBA (`vbaProject.bin`), `14` `.xlsm`, `1` `.xltx` |
| Valid legacy BIFF8 `.xls` decode & `.xls -> .xlsx` roundtrip | **399 / 399** | `477,548` cells, `71,060` formulas, `8,727` merges, `5,563` column widths, `88,454` row heights |
| External OpenDocument `.ods` fixtures | **12 / 12** | `11` valid `.ods` decoded & roundtripped + `1` DoS-protection fixture Fail-Closed |
| External RFC 4180 / edge-case `.csv` fixtures | **7 / 7** | Standard, colon-delimited, headerless, quoted, Latin-1, and NUL-byte CSV decoded & roundtripped |
| Malformed / XXE / xmlbomb / duplicate-ZIP `.xlsx` Fail-Closed | **26 / 26** | Rejected cleanly with typed `OoxmlError` |
| Encrypted OLE2 `.xlsx` containers classified Fail-Closed | **6 / 6** | Classified without panic or silent corruption |
| Malformed / legacy `.xls` containers Fail-Closed | **20 / 20** | Bounded stream/sector validation |
| Genuine evaluated formula differential parity | **121,429 / 121,542 (`99.907%`)** | Enforced CI floor `>= 99.88%`, `formulas_evaluated > 0`, `0` unexpected `#NAME?`; `166` explicit exclusions + `113` mismatches itemized in [FORMULA_PARITY_LEDGER.md](FORMULA_PARITY_LEDGER.md) |

## 2. Visual Parity vs Headless Reference Engine (`47` Workbooks / `119` Pages + `18/18` Reopen)

Measured with `scripts/visual_parity_calc.py --dpi 96 --baseline docs/visual-baseline.json` comparing unified `PageScene` PNG rendering (`xlsx6 render`, with GSUB `liga`/`rlig` + GPOS `kern` shaping, DrawingML anchored images/shapes/textboxes, `<col>`/`<row>`/`<cellStyleXfs>` style inheritance, DataBar `showValue="0"` suppression, deduplicated pixel-snapped borders, and 18 chart kinds) and TrueType `/FontFile2` subset PDF 1.7 export (`xlsx6 pdf` -> `pdftoppm`) against a headless reference spreadsheet engine using metric-compatible open-source fonts (`Carlito` OFL 1.1 for `Calibri`, `Linux Libertine O` / `Liberation Sans Narrow` for `Aptos Narrow`, `Liberation Sans` OFL 1.1 for `Arial`).

| Metric | 10-Workbook Showcase (`30` Pages) | Full Baseline (`47` Workbooks, `119` Pages) | Enforced CI Ratchet (`regression.yml`) |
| :--- | ---: | ---: | :--- |
| Page count parity | **10 / 10** | **47 / 47** | `>= 100` pages, `--max-page-mismatches 1` |
| Whole-page `within16` | **95.61%** | **95.41%** | `>= 93.00%` |
| Whole-page 8×8 Luma `SSIM` | **0.9027** | **0.9122** | `>= 0.8800` + per-page/wb ratchet `<= 0.025` drop |
| Foreground-only `exact` | **32.47%** | **16.59%** | Per-workbook ratchet `<= 4.0pp` drop |
| Foreground-only `within16` | **42.69%** | **27.56%** | Per-workbook ratchet `<= 4.0pp` drop |
| Foreground-only symmetric `±1px within16` | **60.57%** (`+13.91pp`) | **40.22%** | Tracked in `docs/visual-baseline.json` |
| Ink IoU (non-white ink overlap) | **61.73%** (`+5.02pp`) | **44.70%** | Per-workbook ratchet `<= 4.0pp` drop |
| Per-page minimum `SSIM` floor | **0.6847** | **0.6847** | `>= 0.6500` |
| Per-workbook minimum `SSIM` floor | **0.8035** | **0.7632** | `>= 0.7400` |
| Saved `.xlsx`/`.xlsm` reopen in reference engine | — | **18 / 18** (`4` `.xlsm`, `100%` page match) | `scripts/verify_lo_reopen.py` |

## 3. Native CLI PNG == Browser WASM RGBA8 Parity & Self-Roundtrip Determinism

| Gate | Command / Harness | Verified Result |
| :--- | :--- | :--- |
| **Native CLI PNG == WASM RGBA8** | `npm test` (`artifacts/phase4_dx.xlsx`, 96 DPI, identical TrueType face) | **`100.000%` `0-LSB`** (`0` differing bytes across full RGBA8 framebuffer) |
| **Self-Roundtrip Visual Diff** | `xlsx6 init-sample` -> `xlsx6 eval --out` -> `xlsx6 render` -> `xlsx6 render-diff --threshold 2.0` | **`0.0000%` mismatch**, `SSIM = 1.000000`, `PSNR = 99.99 dB` |
| **PDF 1.7 Byte Reproducibility** | `xlsx6 pdf` × 2 -> `cmp -s` | **Byte-identical** (`0` differing bytes) |

## 4. Micro-Benchmarks & Tight `<= 2.0x` CI Regression Ratchet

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
- OOXML `.xlsx` decode median: `~11,450–15,692 µs` (CI regression ceiling: `31,384 µs`)
