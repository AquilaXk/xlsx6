# Formula Parity Ledger

This ledger provides a 100% transparent accounting of every formula cell across all **684** valid OOXML workbooks (`.xlsx`, `.xlsm`, `.xltx`) in the **1,154**-fixture external permissive corpus (`tests/fixtures/external/MANIFEST.sha256.tsv`). Raw machine-readable data is committed in [`docs/FORMULA_PARITY_LEDGER.json`](FORMULA_PARITY_LEDGER.json).

## Summary Accounting

| Category | Count | Share / Notes |
| :--- | ---: | :--- |
| Total formula cells discovered in 684 valid OOXML workbooks | **121,708** | `100%` accounted below (`evaluated + excluded`) |
| Formulas genuinely evaluated and compared against cached `<v>` | **121,542** | Recomputed from scratch via `WorkbookEngine::recalculate_all()` |
| Matched cached `<v>` values | **121,429** | **`99.907%`** parity (CI enforced floor `>= 99.88%`, `0` unexpected `#NAME?`) |
| Remaining mismatches (itemized below) | **113** | `0.093%` across 4 fixtures |
| Explicitly excluded formulas (itemized below) | **166** | Transparently categorized; never silently dropped |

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
| Custom exotic TEXT() fraction/scientific number format pattern | **99** |
| Legacy MODE() direct string / mixed reference coercion edge case | **4** |
| Unsorted approximate binary-search lookup tie-breaking edge case | **3** |
| Legacy implicit-intersection T(range) coercion edge case | **3** |
| Legacy direct text literal coercion in AND() | **1** |
| Array-argument OFFSET() implicit intersection edge case | **1** |
| Single-cell text coercion in SUMPRODUCT() edge case | **1** |
| Circular self-reference error classification (#CYCLE! vs cached #VALUE!) | **1** |

## Remaining Mismatches by Fixture

| Fixture | Mismatches |
| :--- | ---: |
| `apache-poi/test-data/spreadsheet/FormulaEvalTestData_Copy.xlsx` | **13** |
| `apache-poi/test-data/spreadsheet/NumberFormatApproxTests.xlsx` | **12** |
| `apache-poi/test-data/spreadsheet/NumberFormatTests.xlsx` | **87** |
| `apache-poi/test-data/spreadsheet/bug67784.xlsx` | **1** |

## Non-Format Formula Mismatches (Complete List)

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
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!G1008` | `=OFFSET(F7, E7:I7, E7:I7)` | `Number(1.001)` | `Error(Value)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!J1328` | `=SUMPRODUCT(G1330:G1330,I1330:I1330)` | `Error(Value)` | `Number(0.0)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!M1352` | `=T(H12:J12)` | `Text("")` | `Error(Value)` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!N1352` | `=T(L7:N7)` | `Text("")` | `Text("blanksIncl")` |
| `FormulaEvalTestData_Copy.xlsx` | `EverythingTests!O1352` | `=T(J1351:J1353)` | `Text("")` | `Text("non-numeric")` |
| `bug67784.xlsx` | `Sheet1!A9` | `=A9*A9` | `Error(Value)` | `Error(Cycle)` |

*(All 99 custom `TEXT()` format mismatches in `NumberFormatTests.xlsx` and `NumberFormatApproxTests.xlsx` are itemized cell-by-cell in [`docs/FORMULA_PARITY_LEDGER.json`](FORMULA_PARITY_LEDGER.json).)*
