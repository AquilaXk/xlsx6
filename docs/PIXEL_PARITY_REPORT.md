# xlsx6 Visual Parity & Benchmark Report

This report records verified corpus formula parity, headless reference visual parity, Native CLI vs Browser WASM 0-LSB render parity, and micro-benchmark metrics for `xlsx6`.

## 1. External Permissive Corpus Differential (`1,135 / 1,135` Fixtures)

All 1,135 real-world workbooks pinned in `tests/fixtures/external/MANIFEST.sha256.tsv` (`701` `.xlsx`, `14` `.xlsm`, `419` `.xls`, `1` `.xltx`; licenses audited in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)) are accounted Fail-Closed with zero silent skips:

| Category | Verified Result | Notes |
| :--- | ---: | :--- |
| Valid `.xlsx` / `.xlsm` / `.xltx` decode, recalc & roundtrip | **684 / 684** | 100% lossless unknown-part passthrough |
| Valid legacy BIFF8 `.xls` decode | **399 / 399** | Pure-Rust OLE2 & BIFF8 RPN codec |
| Malformed / XXE / xmlbomb / duplicate-ZIP `.xlsx` Fail-Closed | **26 / 26** | Rejected cleanly with typed `OoxmlError` |
| Encrypted OLE2 `.xlsx` containers classified Fail-Closed | **6 / 6** | Classified without panic or silent corruption |
| Malformed `.xls` containers Fail-Closed | **20 / 20** | Bounded stream/sector validation |
| Non-volatile formula differential parity | **121,655 / 121,655 (`100.000%`)** | `0` unexpected `#NAME?` errors |

## 2. Visual Parity vs Headless Reference Engine (`30` Pages, `10` Workbooks)

Measured with `scripts/visual_parity_calc.py --dpi 96` comparing both native pure-Rust TrueType PNG rendering (`xlsx6 render`) and TrueType `/FontFile2` subset PDF 1.7 export (`xlsx6 pdf` -> `pdftoppm`) against a headless reference spreadsheet engine using metric-compatible open-source fonts (`Carlito` OFL 1.1 for `Calibri`, `Linux Libertine O` / `Liberation Sans Narrow` for `Aptos Narrow`, `Liberation Sans` OFL 1.1 for `Arial`).

| Metric | macOS Verified Mean (`30` Pages) | Local Strict Gate (`--strict-pages`) | Ubuntu 24.04 Linux CI Gate (`regression.yml`) |
| :--- | ---: | ---: | ---: |
| Page count parity | **10 / 10 workbooks** | `10 / 10` exact (`--strict-pages`) | `>= 9 / 10` (`--max-page-mismatches 1`) |
| Whole-page exact (`0-LSB`) | **92.77%** | — | — |
| Whole-page `within16` | **95.32%** | `>= 94.00%` | `>= 91.00%` |
| Whole-page 8×8 Luma `SSIM` | **0.8979** | `>= 0.8500` | `>= 0.8500` |
| Whole-page `MAE` (RGB 0–255) | **3.91** | — | — |
| Foreground-only `exact` | **26.65%** | — | — |
| Foreground-only `within16` | **40.55%** | `>= 38.00%` | `>= 22.00%` |
| Foreground-only symmetric `±1px within16` | **48.23%** | `>= 45.00%` | `>= 28.00%` |
| Foreground-only `MAE` (RGB 0–255) | **54.98** | — | — |

On Ubuntu 24.04 (`ubuntu-latest`, headless reference engine 24.2), `regression.yml` installs `fonts-crosextra-carlito`, `fonts-crosextra-caladea`, `fonts-liberation`, `fonts-liberation-sans-narrow`, `fonts-linuxlibertine`, and `fonts-dejavu-core`. `scripts/visual_parity_calc.py` emits a temporary Linux `FONTCONFIG_FILE` (both `<alias>` and strong `<match target="pattern">`) so `Aptos Narrow` resolves to `Linux Libertine O` / `Liberation Sans Narrow` (~`7.30–7.44 px/char` at 12pt) instead of regular-width `Carlito` (~`8.11 px/char`), avoiding the ~9% horizontal column expansion on `Aptos Narrow` templates while calibrating Linux CI Fail-Closed thresholds for FreeType/Cairo vs CoreText hinting differences.

## 3. Native CLI PNG == Browser WASM RGBA8 Parity & Self-Roundtrip Determinism

| Gate | Command / Harness | Verified Result |
| :--- | :--- | :--- |
| **Native CLI PNG == WASM RGBA8** | `npm test` (`artifacts/phase4_dx.xlsx`, 96 DPI, identical TrueType face) | **`100.000%` `0-LSB`** (`0` differing bytes across full RGBA8 framebuffer) |
| **Self-Roundtrip Visual Diff** | `xlsx6 init-sample` -> `xlsx6 eval --out` -> `xlsx6 render` -> `xlsx6 render-diff --threshold 2.0` | **`0.0000%` mismatch**, `SSIM = 1.000000`, `PSNR = 99.99 dB` |
| **PDF 1.7 Byte Reproducibility** | `xlsx6 pdf` × 2 -> `cmp -s` | **Byte-identical** (`0` differing bytes) |

## 4. Micro-Benchmarks

Run locally with:

```bash
cargo build --release -p xlsx6-cli --bin xlsx6 --locked
./target/release/xlsx6 bench --rows 5000 --json
cargo bench --workspace --locked
```

In CI, the `bench-summary` job executes `xlsx6 bench --rows 5000 --json` on every push and pull request and publishes the latency and optimizer speedup table directly to `$GITHUB_STEP_SUMMARY`.
