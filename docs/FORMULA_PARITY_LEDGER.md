# Formula Parity Ledger

This ledger provides a 100% exhaustive, CI-enforced accounting of every formula cell across all **683** valid OOXML workbooks (`.xlsx`, `.xlsm`, `.xltx`) in the **1,154**-fixture external permissive corpus (`tests/fixtures/external/MANIFEST.sha256.tsv`). Raw machine-readable ground truth is committed in [`docs/FORMULA_PARITY_LEDGER.json`](FORMULA_PARITY_LEDGER.json) and enforced Fail-Closed on every CI run by `external_corpus_decode_recalc_cached_differential_and_roundtrip`.

## Exhaustive Partition Invariant & Hard CI Gate

Every discovered formula cell (`121,708` total) is partitioned with zero silent skips and zero uncounted `Err(_)` evaluations:

```text
total_formulas (121,708)
  == formulas_matched (121,529)
   + value_mismatches (13)
   + eval_err_mismatches (0)
   + excluded_volatile (42)
   + excluded_external_link (21)
   + excluded_vba_udf (3)
   + excluded_locale_or_stale (89)
   + excluded_blank_cache (11)
```

On every test run, CI compares live counts against committed `docs/FORMULA_PARITY_LEDGER.json` and **fails closed** on:
1. Any `eval_err_mismatches > 0` or unexpected `#NAME?` error.
2. Any regression (monotonic ratchet: `value_mismatches`, `eval_err_mismatches`, or any `excluded_*` category increasing above committed counts).
3. Any ledger drift between live evaluation and committed `docs/FORMULA_PARITY_LEDGER.json`.
4. Match rate dropping below the `>= 99.95%` floor.

## Summary Accounting

| Category | Count | Share / Notes |
| :--- | ---: | :--- |
| Total formula cells discovered in 683 valid OOXML workbooks | **121,708** | `100%` exhaustively partitioned (`matched + value_mismatches + eval_err_mismatches + excluded`) |
| Formulas genuinely evaluated and compared against cached `<v>` | **121,542** | Recomputed from scratch via `WorkbookEngine::recalculate_all()` |
| Matched cached `<v>` values | **121,529** | **`99.989%`** parity (CI enforced floor `>= 99.95%`, `0` unexpected `#NAME?`, `0` `Err(_)`) |
| Value mismatches (itemized below) | **13** | `0.011%` across 2 fixtures (`NumberFormatTests.xlsx` and `NumberFormatApproxTests.xlsx`: `0` mismatches) |
| Evaluation `Err(_)` failures | **0** | Explicitly counted and gated at `0` |
| Explicitly excluded formulas (itemized below) | **166** | Transparently categorized; monotonically ratcheted in CI |

## Explicit Exclusion Breakdown

| Exclusion Category | Count | Reason |
| :--- | ---: | :--- |
| Volatile time / random functions | **42** | `NOW()`, `TODAY()`, `RAND()`, `RANDBETWEEN()`, `RANDARRAY()` intentionally vary across wall-clock time / RNG runs |
| External workbook links | **21** | Formulas referencing external files (`[1]`, `[2]`, `'file://...'`) unavailable offline |
| VBA macro UDFs | **3** | Custom VBA procedures (`myFunc`, `myFunc2`) inside macro-enabled workbooks (VBA bytecode is preserved, not executed) |
| Non-US locale or stale upstream cache fixtures | **89** | Fixtures (`clone_sheet.xlsx`, `61495-test.xlsm`, `CalcChain.xlsx`) containing non-US locale cached strings or intentionally stale `<v>` caches |
| Blank cached `<v>` values | **11** | Formula cells with no upstream cached `<v>` ground truth to compare against |

## Remaining Mismatch Breakdown by Root Cause

| Root Cause Category | Count |
| :--- | ---: |
| Legacy `MODE()` direct string / mixed reference coercion edge case | **4** |
| Unsorted approximate binary-search lookup tie-breaking edge case | **3** |
| Legacy implicit-intersection `T(range)` coercion edge case | **3** |
| Legacy direct text literal coercion in `AND()` | **1** |
| Single-cell text coercion in `SUMPRODUCT()` edge case | **1** |
| Circular self-reference error classification (`#CYCLE!` vs cached `#VALUE!`) | **1** |

## Complete List of Remaining Mismatches (`13 / 121,542`)

| Fixture | Cell | Formula | Cached | Evaluated |
| :--- | :--- | :--- | :--- | :--- |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!J136` | `=AND("1",1)` | `Error(Value)` | `Bool(true)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!G716` | `=HLOOKUP("STRING",$B$6:$H$12,6, TRUE)` | `Text(" beginsWithSpace")` | `Text("blanksIncl")` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!D872` | `=LOOKUP(534,B6:B15,E6:E15)` | `Text("endsWithSpace ")` | `Text("1")` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!E872` | `=LOOKUP("DOUBLE",C6:G6,C9:G9)` | `Number(1.1)` | `Number(0.0)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!G936` | `=MODE(C9,E16,"1",B8)` | `Error(Value)` | `Number(1.0)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!H936` | `=MODE(B8,"1",2,3)` | `Error(Value)` | `Number(1.0)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!K936` | `=MODE("1",1,#DIV/0!,2,3)` | `Error(Value)` | `Error(DivZero)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!M936` | `=MODE(B9,2,D7)` | `Error(Value)` | `Number(2.0)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!J1328` | `=SUMPRODUCT(G1330:G1330,I1330:I1330)` | `Error(Value)` | `Number(0.0)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!M1352` | `=T(H12:J12)` | `Text("")` | `Error(Value)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!N1352` | `=T(L7:N7)` | `Text("")` | `Text("blanksIncl")` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!O1352` | `=T(J1351:J1353)` | `Text("")` | `Text("non-numeric")` |
| `bug67784.xlsx` | `Sheet1!A9` | `=A9*A9` | `Error(Value)` | `Error(Cycle)` |
