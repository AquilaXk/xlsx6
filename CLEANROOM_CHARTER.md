# xlsx6 Clean-Room Engineering Charter

## 1. Scope of Permitted Reference (Dirty-Room Analysis)

Engineers and specification authors may study external open-source Excel engines (`ironcalc/IronCalc`, `qax-os/excelize`) and ECMA-376 (Office Open XML) standards solely at the **behavioral, algorithmic, and test-scenario level**:

1. Execution flow and subsystem boundaries (sparse sheet storage, formula lexer/parser precedence, dependency DAG recalculation, OOXML OPC packaging).
2. Known algorithmic bottlenecks and edge cases (such as bounding full-column `A:A` references to populated sheet extents rather than iterating 1,048,576 rows, and preserving unrecognized OOXML parts byte-for-byte across round-trip saves).
3. Black-box input/output test matrices, error precedence rules (`#CYCLE!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!`, `#N/A`), and differential oracle verification against LibreOffice Calc and `openpyxl`.

## 2. Strictly Prohibited Conduct (Cheating / Taint Triggers)

Any of the following invalidates a commit and fails the clean-room gate:

1. Copy-pasting source code, test files, XML templates, or lookup tables from `IronCalc`, `excelize`, or any other repository.
2. Line-by-line or struct-by-struct transliteration (1:1 renaming of external types, module layouts, or function signatures).
3. Viewing or referencing copyleft or proprietary spreadsheet repositories (`HyperFormula` v4+, LibreOffice Calc MPL source, ONLYOFFICE AGPL source, SheetJS proprietary builds).

## 3. Automated Structural Enforcement

Every phase must pass three gates before advancing:

1. `python3 scripts/cleanroom_audit.py`: Checks source originality, bans external identifier fingerprints and forbidden license headers, and enforces `unsafe`-free Rust across all engine crates.
2. `cargo test --workspace`: Runs unit and integration behavior tests across `xlsx6-grid`, `xlsx6-formula`, `xlsx6-ooxml`, and `xlsx6-edit`.
3. `python3 scripts/oracle_verify.py`: Runs black-box differential verification of `.xlsx` files emitted by `xlsx6` against `openpyxl` and headless LibreOffice Calc recalculation.
