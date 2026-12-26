# Changelog

All notable changes to `xlsx6` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.1] - 2026-12-26

### Fixed
- **Prevent Double Rendering & Pagination of Preserved OOXML Charts (`xlsx6-render`)**: Skipped synthesized programmatic `ChartSpec` entries in `plan_sheet_pages` and `build_page_scene` when the backing `xl/charts/<id>.xml` part already exists in `preserved_parts`, restoring exact page-count and visual parity for `custom_theme_colors.xlsx`, `Book1.xlsx`, and `WithChart.xlsx`.
- **Rust 1.101 Clippy Compliance (`xlsx6-formats`)**: Collapsed the `database-range` guard condition in `ods_extended/parity_io.rs` while preserving Rust 1.80 MSRV compatibility.

## [0.3.0] - 2026-12-26

### Breaking Changes
- **Trimmed internal rendering & rasterizer plumbing from public API (`xlsx6-render`, `xlsx6`)**:
  - Narrowed internal `PageScene` IR types and builders (`PageScene`, `PageSceneCell`, `PageSceneBorder`, `PageSceneSparkline`, `PageSceneChart`, `PageSceneChartKind`, `PageSceneDrawing`, `PageSceneDrawingKind`, `build_page_scene`, `render_page_scene_to_fb`, `render_page_scene_to_svg`) to `pub(crate)` while keeping the high-level `render_sheet_pages_to_svg` and `render_workbook_pages_to_svg` entry points public.
  - Narrowed low-level internal rasterization and encoding helpers (`vector_canvas` primitives `blend_pixel_cov`, `blit_alpha_mask_clipped`, `draw_truetype_text_clipped`, `fill_*_aa`, `stroke_*_aa`; `pdf_subset` helpers `adler32`, `sfnt_checksum`, `zlib_compress_pdf`; `pixel_rasterizer` 6×8 bitmap helpers; `ooxml_drawing_io` `blit_scaled_rgba_image`/`rasterize_drawing_shape`; and `ttf_shaping` character predicates) from top-level crate re-exports to shrink the public API surface below `4,053` items.
  - Extended `ParsedOoxmlChart` with `anchor_ext_emu` and `ParsedOoxmlSeries` with `tx_formula_ref`, `cat_formula_ref`, and `fill_argb` to support `<xdr:oneCellAnchor>` and live workbook series resolution.

### Added
- **Exhaustive Formula Parity Ledger CI Hard Gate (`crates/xlsx6/tests/external_corpus_differential.rs`)**:
  - Partitioned all `121,708` corpus formulas exhaustively (`matched + value_mismatches + eval_err_mismatches + excluded_*`, zero uncounted `Err(_)` evaluations) and enforced strict monotonic ratchet + zero-drift checking against `docs/FORMULA_PARITY_LEDGER.json`.
- **3-Layer Saved & Post-Edit Reference Reopen Verification (`scripts/verify_lo_reopen.py`, `xlsx6 eval --set`)**:
  - Added repeatable `--set [Sheet!]A1=VALUE` cell/formula mutation support to `xlsx6 eval`.
  - Upgraded `scripts/verify_lo_reopen.py` to enforce clean reopen + 100% page-count parity, `pdftotext` preserved and post-edit cell/formula verification (including byte-identical `vbaProject.bin` on `.xlsm`), and `pdftoppm` SSIM + Ink IoU visual fidelity.
- **Non-Bypass SemVer Baseline Guard (`scripts/run_semver_checks.sh`)**:
  - Always runs `cargo-semver-checks` against the prior baseline revision (forbidding same-commit bypasses and in-place baseline advances within the same `X.Y.Z` version) and requires a documented `### Breaking Changes` section in `CHANGELOG.md` for breaking version bumps.
- **Monotonic Visual Baseline Guard & Worst-Workbook Quality Queue (`scripts/visual_parity_calc.py`, `docs/QUALITY_QUEUE.md`)**:
  - Added `fg_px`, `ref_fg_px`, `act_fg_px`, `ink_iou_1px_pct`, and `fg_sparse` metrics, enforced monotonic non-regression on `--write-baseline`, and added tracked `docs/QUALITY_QUEUE.md`.

### Fixed
- **Formula Parity (`121,429 -> 121,529 / 121,542`, `99.989%`, `113 -> 13` mismatches)**:
  - Fixed scientific-notation zero mantissa slot filling and trailing `?` decimal space padding (`12/12` `NumberFormatApproxTests.xlsx` mismatches resolved).
  - Fixed mixed/pure fraction formatting (`0`-padded denominators, hidden fraction suffix/blank-width calculation, zero-numerator pure fractions, and hidden-integer separator spacing; `87/87` `NumberFormatTests.xlsx` mismatches resolved).
  - Fixed `OFFSET` row/column delta implicit intersection (`eval_arg_scalar`).
- **Full 684-Workbook `compare_preserved_parts(true)` Roundtrip**:
  - Preserved unmodified `xl/comments*.xml` byte-for-byte, avoided injecting `xl/xlsx6Metadata.json` when only standard OOXML metadata is present, preserved unreferenced sheets on empty-sheet workbooks (`BadWorkbook.xlsx`), and excluded regenerated `xl/sharedStrings.xml` in `compare_ooxml_packages`.
- **Visual Rendering & Linux `47/47` Page Parity**:
  - Normalized ECMA-376 `00RRGGBB` opaque RGB/indexed colors to `0xFFRR_GGBB` in `StyleRegistry::resolve_color_argb` (fixing invisible PNG fills in `customIndexedColors.xlsx` and `48962.xlsx`).
  - Added `<xdr:oneCellAnchor>` chart anchoring, live workbook `<c:numRef>`/`<c:strRef>` series resolution, and series `<a:srgbClr>` fill colors (`123233_charts.xlsx`).
  - Added `&L`/`&C`/`&R` aligned multi-line print header/footer layout across PNG, SVG, and PDF.
  - Mapped CJK default normal fonts (`宋体`, `SimSun`, `DengXian`, `Microsoft YaHei`) in Linux Fontconfig to align Linux CI page counts (`45/47 -> 47/47`, 100%).

## [0.2.0] - 2026-12-25

### Added
- **Unified `PageScene` IR across PNG, SVG, and PDF 1.7 (`xlsx6-render`, `xlsx6`, `xlsx6-cli`)**:
  - Added `PageScene`, `PageSceneCell`, `PageSceneBorder`, `PageSceneSparkline`, `PageSceneChart`, `PageSceneChartKind`, `PageSceneDrawing`, `PageSceneDrawingKind`, `build_page_scene`, `render_page_scene_to_fb`, `render_page_scene_to_svg`, `render_sheet_pages_to_svg`, and `render_workbook_pages_to_svg`.
  - Unified PNG, SVG 1.1, and PDF 1.7 backends onto one shared `PageScene` IR so background pictures, cell fills, gridlines, headings, DataBars, IconSets, sparklines, deduplicated borders, clipped/wrapped typography with sibling overflow, programmatic/OOXML charts, anchored DrawingML images/shapes/textboxes, and headers/footers render identically across all three formats.
- **119-Page Visual Parity Baseline Ratchet & Reopen Gate**:
  - Expanded `scripts/visual_parity_calc.py` and `.github/workflows/regression.yml` from 10 workbooks (30 pages) to 47 real-world corpus workbooks (119 pages, 47/47 page-count match, mean SSIM `0.9122`, min page SSIM `0.6847`) with per-page and per-workbook regression ratchets in `docs/visual-baseline.json`.
  - Added `scripts/verify_lo_reopen.py` to verify that saved `.xlsx` and `.xlsm` roundtrip outputs reopen cleanly in the headless reference engine with 100% page-count parity (`18/18` including `4` `.xlsm` files).
- **Transparent Formula Parity Ledger & External ODS/CSV Corpus**:
  - Added `docs/FORMULA_PARITY_LEDGER.json` and `docs/FORMULA_PARITY_LEDGER.md` itemizing all 121,708 corpus formulas (evaluated, matched, 166 explicitly excluded by category, and 113 remaining mismatches) and removed contradictory wording from READMEs.
  - Added 12 MIT-licensed `.ods` fixtures and 7 MIT-licensed `.csv` fixtures to `tests/fixtures/external/MANIFEST.sha256.tsv` (`1,154` total SHA-256 verified fixtures) with end-to-end decode and roundtrip tests.
- **Seeded Fuzz Corpus & Tight `<= 2.0x` Benchmark Ratchet**:
  - Populated `fuzz/corpus/<target>/` with 28 minimized real seeds across all 7 libFuzzer targets and added scheduled 60-second extended fuzzing in `.github/workflows/security.yml`.
  - Upgraded `xlsx6 bench` to warm-up + median-of-5 timing (`--warmup 1 --iters 5`) and tightened `docs/bench-baseline.json` / `scripts/check_bench_regression.py` to enforce a strict `<= 2.0x` regression ceiling.
- **SemVer Baseline Governance**:
  - Enforced in `scripts/run_semver_checks.sh` that `docs/api/semver-baseline.txt` declares a version matching both workspace `Cargo.toml` and a documented `CHANGELOG.md` release entry.

### Changed
- **Public API Boundary (`0.1.0 -> 0.2.0`)**:
  - Updated workspace version across all 9 crates and `web-demo/` to `0.2.0` to establish the clean post-feature-split and unified `PageScene` API boundary (`docs/api/public-api-snapshot.txt`, `docs/api/semver-baseline.txt`).

### Fixed
- **CI & Security Pinning**: Fixed the truncated 35-char `actions/upload-artifact` SHA in `.github/workflows/ci.yml` to the full 40-char `v6.0.0` SHA (`b7c566a772e6b6bfb58ed0dc250532a479d7789f`).
- **Full 684-Workbook OOXML Roundtrip (`compare_ooxml_packages`)**: Fixed table-only AutoFilter synthesis, missing `<pageSetup scale="..."/>`, DXF theme tint flattening and omitted auto/alignment attributes, malformed `//>/>` closing tags when rewriting worksheet hyperlink `.rels`, dropped worksheet background `<picture r:id/>` elements, and `paperSize="0"` emission.
- **TrueType Shaping & Rendering**: Filtered OpenType GSUB lookups via `FeatureList` to `liga`/`rlig` (preventing unintended `sups`/`subs` substitution on body text), aligned default `paperSize=0` pagination to A4 including DrawingML extents, and aligned DataBar opacity, pixel-snapped borders, and vertical text baselines.
- **Formula Engine Edge Cases**: Fixed `DEVSQ` empty-input `#NUM!` and `SUMX2MY2`/`SUMX2PY2`/`SUMXMY2` zero-pair `#DIV/0!`, raising verified corpus formula parity to `121,429 / 121,542 (99.907%)`.

## [0.1.0] - 2026-12-25

### Added
- **9-crate zero-dependency pure-Rust workspace**:
  - `xlsx6-grid`: 3-level 64-bit sparse bitboards (`HierBitTree64`), `HierColZoneMap`, 2D STR R-Tree spatial index, `EpochCacheStore`, delta-varint undo journal, ECMA-376 number/date formatter, conditional formatting, AutoFilter, and locale collation.
  - `xlsx6-formula`: 508 synchronized spreadsheet functions across 6 locales (`en-US`, `ko-KR`, `ja-JP`, `de-DE`, `fr-FR`, `es-ES`), Dynamic Arrays & `#SPILL!`, 64-bit packed bytecode VM, `RobinHoodLookupIndex`, cost-based `CalcQueryOptimizer`, matrix/SVD/`GROUPBY`/`PIVOTBY`, statistical, financial, time-series, and symbolic algebra engines.
  - `xlsx6-ooxml`: Fail-Closed ZIP64 + bounded DEFLATE, 64-bit SWAR XML/CSV lexer, streaming SAX reader/writer, MS-OFFCRYPTO Agile Encryption (SHA-256/512, HMAC, AES-CBC), DrawingML color transforms, and bidirectional PivotTable/Chart OOXML codecs.
  - `xlsx6-edit`: Multi-sheet `WorkbookEngine`, fluent `WorkbookBuilder`, Undo/Redo action bus & JSON wire bridge, PivotTables, AutoFilter, Data Validation, GoalSeek, 3-way semantic diff/merge, and collaborative CRDT operations.
  - `xlsx6-formats`: BIFF8 `.xls` RPN codec & OLE2 writer, OpenDocument `.ods` & OpenFormula codec, RFC 4180 / CP949 CSV codec, HTML5/GFM/LaTeX/SQL exporters, LP/MILP/L-BFGS-B solver, ETL, OLAP cube, ETS/Monte Carlo, and dense linear algebra/FFT.
  - `xlsx6-render`: Pure-Rust TrueType SFNT/TTC parser & 8x supersampled analytic rasterizer, BiDi/UAX #14 shaping, pure-Rust baseline & progressive JPEG decoder, anti-aliased vector canvas & chart renderer, print pagination, and TrueType `/FontFile2` subset PDF 1.7 exporter.
  - `xlsx6`: Unified public facade crate with `Send + Sync` API tests, AST-aware property tests + structured mutation fuzzer, 1,135-fixture Fail-Closed differential suite, and pure-Rust benchmarks.
  - `xlsx6-cli`: Standalone zero-dependency CLI (`eval`, `inspect`, `render`, `pdf`, `diff-calc`, `verify-corpus`, `explain-plan`, `bench`) with direct end-to-end integration tests.
  - `xlsx6-wasm` & local WebAssembly Studio (`web-demo/`): Pure-Rust `wasm32-unknown-unknown` `cdylib` (`0` imports, `23` exports), deterministic `--remap-path-prefix` builds with Fail-Closed SHA-256 `PROVENANCE.json`, 19/19 host office shell MessagePort embed RPCs, `host-fonts-v1`, React/Vue/Web Component/WebGPU adapters, and 100% 0-LSB Native CLI == WASM render parity.
- **DevSecOps & Release Automation**:
  - CI pipeline with hygiene audit, `rustfmt`, strict `clippy`, strict `rustdoc`, MSRV (`1.80.0`) check, multi-OS tests, deterministic WASM provenance verification, self-contained visual & determinism gate, benchmark summary, and SonarCloud LCOV coverage integration.
  - Security workflow with pinned Trivy (vuln/secret/misconfig) and Semgrep SAST SARIF scans.
  - Regression workflow with 1,135-fixture SHA-256 manifest verification, benchmarks, headless reference recalculation oracle, and enforced visual parity gates.
  - Tag-triggered Release CD producing 4-target native CLI archives, WASM bundle + standalone `.wasm`, CycloneDX 1.5 SBOM, `SHA256SUMS.txt`, and GitHub Release assets.
- **Community & Governance Files**:
  - Added `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, `.editorconfig`, `.gitattributes`, and `.github/PULL_REQUEST_TEMPLATE.md`.
