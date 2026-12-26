# xlsx6 Visual Quality Queue & Foreground Metric Analysis

This document tracks the worst-performing workbooks in the 47-workbook (`119`-page) visual parity suite across both the **Linux CI-enforced profile** (Ubuntu 24.04 headless reference engine 24.2) and the **macOS local profile** (headless reference engine 26.x), diagnoses the **high-SSIM / low-IoU foreground metric paradox**, and records completed Round 3 fixes alongside concrete next-round targets.

## 1. Root-Cause Resolution of the `SSIM >= 0.98 / IoU < 10%` Paradox

Whole-page 8×8 Luma `SSIM` weights every pixel equally, so a sparse worksheet page where `98%–99.5%` of pixels are white background scores `SSIM >= 0.98` even when the remaining `0.5%–2%` of ink pixels are missing, shifted by `1–2 px`, or rendered with a different background fill.

`scripts/visual_parity_calc.py` now reports five foreground diagnostics on every page and in `docs/visual-baseline.json` so sparse-ink anomalies are never masked by whole-page SSIM:
- `fg_px` (`ref_fg_px` / `act_fg_px`): exact non-white ink pixel counts (`min(R,G,B) < 248`).
- `fg_sparse`: boolean flag set when foreground ink occupies `< 2.0%` of the page (`fg_pct_of_page < 2.0`).
- `fg_within16_pct` & `fg_within16_1px_pct`: foreground pixel color match within `±16` RGB tolerance, exact and with `±1 px` morphological shift tolerance.
- `ink_iou_pct` & `ink_iou_1px_pct`: non-white ink mask overlap (exact and `±1 px` dilated), distinguishing missing/wrong ink from `1 px` glyph/gridline phase shifts (for example, `PRICE_YIELD.xlsx` shows `IoU = 38.2%` exact vs `IoU±1 = 87.6%` within `±1 px`).

Diagnosing every workbook with `SSIM >= 0.90` and `IoU < 15%` separated **three real `xlsx6` rendering defects (fixed in Round 3)** from **three structural / reference-engine differences**:

### Fixed in Round 3 (Real Rendering Defects)

| Workbook | Before (macOS) | After (macOS) | Root Cause & Fix |
| :--- | :--- | :--- | :--- |
| `customIndexedColors.xlsx` (1p) | `SSIM 0.9903`, `fg_w16 4.10%`, `IoU 0.59%` | **`SSIM 0.9925`, `fg_w16 55.35%`, `IoU 54.39%`** (`+53.80pp`, 92×) | ECMA-376 custom `<indexedColors><rgbColor rgb="00XXXXXX"/>` entries carry alpha `0x00` for opaque colors; `StyleRegistry::resolve_color_argb` now normalizes alpha `0x00 -> 0xFF` for non-zero RGB entries. |
| `custom_theme_colors.xlsx` (3p) | `SSIM 0.9525`, `fg_w16 62.60%`, `IoU 38.32%` | **`SSIM 0.9647`, `fg_w16 71.06%`, `IoU 84.12%`** (`+45.80pp`) | Parsed `<c:dPt>` per-slice `<a:srgbClr>` fills and `<c:chartSpace><c:spPr><a:noFill/>` / `<a:ln><a:noFill/>` on pie charts (`p2 fg_exact 0.00% -> 77.66%`, `p3 IoU 0.00% -> 100.00%`). |
| `123233_charts.xlsx` (2p) | `SSIM 0.8949`, `fg_w16 2.24%`, `IoU 1.17%` | **`SSIM 0.8475`, `fg_w16 16.48%`, `IoU 28.69%`** (`+27.52pp`, 24×) | Added `<xdr:oneCellAnchor>` (`cx`/`cy` EMU extents), live workbook `<c:numRef>`/`<c:strRef>` chart series resolution when `<c:numCache>` is omitted, `<c:firstSliceAng>`, `<c:dPt>` slice colors, `<a:gradFill>`, and `<a:ln>` stroke colors across 4 charts (`p2 IoU 0.00% -> 38.39%`). |
| `48962.xlsx` (2p) | `SSIM 0.9264`, `fg_w16 4.73%`, `IoU 3.13%` | **`SSIM 0.9233`, `fg_w16 10.73%`, `IoU 10.76%`** (`+7.63pp`) | Same `00RRGGBB` custom indexed color alpha normalization restored opaque cell fills on p1 (`p1 IoU 6.26% -> 21.51%`). |
| `HeaderFooterComplexFormats.xlsx` (1p) | `SSIM 0.9747`, `fg_w16 5.73%`, `IoU 8.40%` | **`SSIM 0.9879`, `fg_w16 5.36%`, `IoU 15.10%`** (`+6.70pp`, `IoU±1 34.65%`) | Implemented `&L`/`&C`/`&R` multi-line print header/footer layout in `PageScene` across PNG, SVG, and PDF. |
| `45540_form_Header.xlsx` & `45540_form_Footer.xlsx` (Linux CI) | Linux `LO=4 vs png=2` (**`45/47`** page parity) | **Linux `LO=2 vs png=2` (`47/47`, 100% page parity)** | Mapped `宋体`, `SimSun`, `DengXian`, and `Microsoft YaHei` in `write_linux_fontconfig` to metric-compatible proportional faces (`Linux Libertine G/O`) so Linux CI enforces `--strict-pages` (`47/47`). |

### Fixed in Wave 1 (Rendering & Harness Parity Fixes)

| Workbook / Area | Before (macOS R3) | After (macOS Wave 1, full 64/64 SSIM) | Root Cause & Fix |
| :--- | :--- | :--- | :--- |
| Canvas dimension parity (19 pages) | `100 / 119` (`19` US Letter vs A4 mismatches) | **`118 / 119` (`99.2%`)** | Omitted `<pageSetup paperSize="..."/>` now defaults to `1` (US Letter) per ECMA-376 §18.3.1.64 while preserving explicit `paperSize="0"` -> A4; only binary `printerSettings1.bin` (`HeaderFooterComplexFormats.xlsx`) remains. |
| `tableStyle.xlsx` (1p) | `IoU 49.96%`, `FG exact 34.07%` | **`IoU 97.12%` (`+47.16pp`), `FG exact 87.31%` (`+53.24pp`)** | Parsed `<tableStyleInfo>` (`name` + stripe/column flags) from `xl/tables/*.xml` and custom `<tableStyles>` DXF elements from `xl/styles.xml` (`TestTableStyle`). |
| `ExcelTables.xlsx` & `WithTable.xlsx` | `FGw16 3.33%` / `41.41%` | **`FGw16 71.94%` (`+68.61pp`) / `83.31%` (`+41.90pp`)** | Replaced hardcoded `"TableStyleMedium2"` with actual `<tableStyleInfo name="..."/>` resolution. |
| `TextFormatTests.xlsx`, `DateFormatTests.xlsx`, `DateFormatNumberTests.xlsx`, `GeneralFormatTests.xlsx` | `IoU 8.2%–13.8%`, `FGw16 2.5%–4.0%` | **`IoU 28.2%–46.7%` (`+18–35pp`), `FGw16 20.6%–35.9%`** | Parsed/rendered `<printOptions gridLines headings horizontalCentered verticalCentered/>` with pixel-snapped black print gridlines and `28.5 × 12.75 pt` white/black print headings across PNG/SVG/PDF. |
| `tables_issue_1735.xlsx` (2p) | `IoU 10.79%`, `FGw16 1.61%` | **`IoU 40.83%` (`+30.03pp`), `FGw16 11.80%`** | `<printOptions>` centering + `<tableStyleInfo>` resolution. |
| `45540_form_Header.xlsx` & `45540_form_Footer.xlsx` | `IoU 19.95%` / `24.64%` | **`IoU 31.28%` (`+11.33pp`) / `45.92%` (`+21.27pp`, `SSIM 0.8532`)** | `<printOptions>` horizontal/vertical centering + `hair`/`dashDot` border kinds. |
| `conditional_formatting_with_formula_on_second_sheet.xlsx` (1p) | `IoU 3.10%` (worst workbook!), `FG±1px 4.88%` | **`IoU 17.64%` (`5.7×`), `IoU±1 98.30%`, `FG±1px 79.93%` (`16×`)** | Fixed inverted `cellStyleXfs` `applyBorder="1"` / `applyFill="1"` inheritance (`borderId="0"` overrides base border instead of inheriting bogus borders on `A3:A23`). |
| `simple-monthly-budget.xlsx` & `62629_toMerge.xlsx` | `IoU 29.08%` / `21.00%` | **`IoU 42.09%` (`+13.01pp`) / `36.22%` (`+15.22pp`)** | Loaded additional standard OS font faces (`Georgia`, `Times New Roman`/`Liberation Serif`, `Caladea`, `Liberation Sans Narrow`, `Verdana`, `Tahoma`, `Courier New`) and `<printOptions>` centering. |
| Typography & harness integrity | 2×2 subsampled SSIM; silent dim mismatch; PairPos Fmt 1 only; RTL double-reversal | **Full 64/64 8×8 SSIM; `--strict-dims`/`--max-dim-mismatches`; GPOS `PairPos` Format 2 class kerning; RTL single-reversal; explicit `<b val="0"/>` / `<u val="none"/>`** | Eliminated subsampling inflation, silent dimension mismatch masking, RTL double-reversal, and font boolean false positives. |

### Structural / Reference-Engine Differences (Documented, Not Masked)

1. **Ubuntu 24.04 reference engine `24.2` lacks OOXML `tableStyleInfo` banded fills** (implemented in `25.x+` on macOS): `WithTable.xlsx`, `tableStyle.xlsx`, `TablesWithDifferentHeaders.xlsx`, and `table-sample.xlsx`.
2. **macOS reference engine `26.x` leaks `cellStyleXfs` fill over `fillId="0" applyFill="1"`** (`yearly_calendar.xlsx`): `cellXfs[6,8,9]` explicitly specify `fillId="0" applyFill="1"` to override `Cal - Background`/`Cal - Title`/`Cal - Month`'s `#FDFAF6` fill per ECMA-376 §18.8.45. Both `xlsx6` and Ubuntu `24.2` render white (Ubuntu CI run `51879311630`: `IoU 33.81% -> 65.84%`, `IoU±1 44.96% -> 87.03%`, `FG exact 19.92% -> 39.98%`, removing 124,325 bogus cream pixels), whereas macOS `26.x` leaks `#FDFAF6` (`macOS IoU 34.50%`).
3. **Sparse foreground denominator sensitivity (`fg_sparse = true`)**: On pages with `< 2%` ink pixels (`< ~18,000` non-white pixels out of `~890,000`), a `1–2 px` font-advance shift in 1-pixel strokes causes steep exact `IoU` drops while `IoU±1` remains `35%–98%` and whole-page `SSIM` stays `>= 0.95`.
4. **Binary `xl/printerSettings/*.bin` DEVMODE blobs** (`HeaderFooterComplexFormats.xlsx`, `1/119` dim mismatch) and **EMF/WMF vector metafiles** (`WithDrawing.xlsx`, `48962.xlsx p2`) remain out of Pure-Rust Zero-3P scope (`PD-015`).

## 2. Active Worst-Workbook Quality Queue (Post-Round 3)

Ordered by priority across both Linux CI and macOS profiles. Every entry lists the concrete root cause and next-round engineering target.

### Priority A — Lowest Whole-Page `SSIM` (Layout, Font Advance & Multi-Line Metrics)

| Rank | Workbook | Pages | Linux CI (`SSIM` / `IoU`) | macOS (`SSIM` / `IoU`) | Primary Root Cause | Next-Round Target |
| :---: | :--- | :---: | :---: | :---: | :--- | :--- |
| 1 | `number_format_colors.xlsx` | 2 | `0.7631` / `12.11%` | `0.7632` / `12.83%` | Dense colored number-format strings with slight cumulative vertical row-height drift and sub-pixel glyph advance differences | Calibrate default row-height rounding & colored negative format alignment (`SSIM >= 0.80`) |
| 2 | `45540_form_Header.xlsx` | 2 | `0.7889` / `19.76%` | `0.7884` / `19.95%` | CJK `宋体` 12pt form grid (page count now `2/2` on both Linux and macOS); remaining horizontal drift from Latin-substitute glyph widths | Load metric-tuned CJK fallback advance table for `SimSun`/`宋体` (`SSIM >= 0.82`) |
| 3 | `56702.xlsx` | 10 | `0.7925` / `37.72%` | `0.7925` / `37.72%` | 10-page dense tabular report (`IoU±1 = 81.6%`); `1 px` vertical/horizontal phase offset across rows | Tighten cumulative row-height snapping to reduce `1 px` vertical drift (`SSIM >= 0.83`) |
| 4 | `45540_form_Footer.xlsx` | 2 | `0.8018` / `24.52%` | `0.8014` / `24.64%` | Same CJK `宋体` 12pt form grid as `45540_form_Header.xlsx` (`2/2` pages on both platforms) | Shared CJK fallback advance tuning (`SSIM >= 0.83`) |
| 5 | `yearly_calendar.xlsx` | 2 | `0.8049` / `33.81%` | `0.8035` / `84.12%` | Calendar grid cell padding and Linux 24.2 table/fill differences (`p1 SSIM 0.6847` floor) | Refine calendar day-cell vertical centering & header font metrics (`min_page_ssim >= 0.72`) |
| 6 | `DateFormatTests.xlsx` | 3 | `0.8046` / `11.58%` | `0.8323` / `13.83%` | Narrow date format columns with `1–2 px` right-alignment advance drift | Tune numeric/date right-padding (`2 px` cell inset) & digit width (`IoU >= 22%`) |
| 7 | `GeneralFormatTests.xlsx` | 3 | `0.8148` / `7.39%` | `0.8441` / `9.88%` | General number rounding (`11`-digit significant precision) & scientific notation widths (`min_page_ssim 0.6530` on Linux) | Align `General` auto-width precision rules with ECMA-376 (`min_page_ssim >= 0.72`) |
| 8 | `123233_charts.xlsx` | 2 | `0.8633` / `42.16%` | `0.8475` / `28.69%` | 4 charts now render (up from blank Linux `IoU 1.16%` / macOS `1.17%`); remaining gap is chart plot-area margin, axis tick labels, and multi-bar width ratio | Match OOXML `<c:plotArea><c:layout>` manual layout boxes & axis label placement (`SSIM >= 0.88`, `IoU >= 45%`) |

### Priority B — Lowest Foreground `Ink IoU` (After Round 3 Fixes)

| Rank | Workbook | Pages | Linux CI `IoU` | macOS `IoU` | Root Cause Classification | Next-Round Target |
| :---: | :--- | :---: | :---: | :---: | :--- | :--- |
| 1 | `conditional_formatting_with_formula_on_second_sheet.xlsx` | 1 | `3.48%` | `3.10%` | Reference engine trims empty styled/CF cells outside populated print bounds (`fg_sparse = true`) | Verify print-extent trimming rule for empty CF cells vs ECMA-376 |
| 2 | `TextFormatTests.xlsx` | 2 | `7.33%` | `8.20%` | Sparse text-format test grid (`fg_sparse`), `2 px` column advance drift | Tighten default column-width pixel formula (`mdw`) |
| 3 | `48962.xlsx` | 2 | `23.98%` | `10.76%` | Improved from `14.76%` (Linux) / `3.13%` (macOS) via `00RRGGBB` fix; p2 has sparse text/borders shifted horizontally | Refine p2 column-width calculation (`IoU >= 25%`) |
| 4 | `tables_issue_1735.xlsx` | 2 | `10.79%` | `10.79%` | Sparse table test (`SSIM 0.9898`, `fg_sparse = true`), AutoFilter dropdown arrow & column widths | Render AutoFilter header glyphs & align header padding |
| 5 | `DateFormatNumberTests.xlsx` | 3 | `11.85%` | `12.14%` | Narrow formatted-date columns with slight horizontal text shift | Shared numeric/date padding fix |
| 6 | `IS_INFORMATION.xlsx` | 2 | `13.44%` | `13.44%` | Sparse boolean/error test matrix (`TRUE`/`FALSE` centered alignment width) | Align centered boolean glyph advance |
| 7 | `HeaderFooterComplexFormats.xlsx` | 1 | `14.91%` | `15.10%` | Improved from `7.86%` (Linux) / `8.40%` (macOS) (`SSIM 0.9765 -> 0.9898` Linux, `0.9747 -> 0.9879` macOS); remaining gap is `&"Font,Bold"` per-run header font switches & `&G` header image sizing | Add inline header/footer `&"Font"`/`&NN` font-size run switching (`IoU >= 30%`) |
| 8 | `simple-monthly-budget.xlsx` | 2 | `29.06%` | `29.08%` | `Century Gothic` / `Georgia` chart budget template; Linux converged with macOS (`29.06%` vs `29.08%`, `SSIM 0.9037` vs `0.9052`) after R3 chart fill/noFill alignment | Calibrate `Century Gothic` metric substitute & chart plot padding (`IoU >= 45%`) |
| 9 | Linux-only `tableStyleInfo` workbooks (`WithTable`, `tableStyle`, `TablesWithDifferentHeaders`, `table-sample`) | 6 | `2.6%–10.9%` | `50.0%–92.6%` | Ubuntu 24.04 reference engine `24.2` does not paint `tableStyleInfo` fills (fixed in `25.x+`) | Tracked separately; Linux CI ratchet will jump automatically when CI runner upgrades to `25.x+` |
