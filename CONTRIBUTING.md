# Contributing to xlsx6

Thank you for your interest in contributing to `xlsx6`. This repository follows strict pure-Rust, zero-dependency, and safety invariants enforced automatically in CI.

## Architectural & Hygiene Rules

Before opening a pull request, please verify that your contribution adheres to all workspace invariants:

1. **Zero external Cargo dependencies**: `Cargo.lock` must contain only the 9 workspace crates (`0` third-party crates). All algorithms, codecs, and rasterizers are implemented in pure Rust (`std` only).
2. **100% safe Rust**: Every crate target enforces `#![forbid(unsafe_code)]` (`xlsx6-wasm` enforces `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` with `0` `unsafe` blocks). No `unsafe` blocks, no non-test `.unwrap()` or `todo!()`, and no file-level `#![allow(clippy::...)]` suppressions in `src/`.
3. **Modern Rust module layout**: Use Rust 2018+ `<module>.rs` files; legacy `mod.rs` files are forbidden.
4. **Original specification-driven engineering**: See [`docs/ARCHITECTURE_SPEC.md`](docs/ARCHITECTURE_SPEC.md) and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md). Never copy code from external repositories, and never introduce copyleft or proprietary material.
5. **Fail-Closed untrusted input handling**: All archive, XML, BIFF8, ODS, CSV, font, and WASM payload parsers must enforce explicit byte, entry, ratio, and nesting bounds and reject malformed inputs cleanly.
6. **Neutral terminology**: Refer to specifications and standards (`ECMA-376 SpreadsheetML`, `ODF 1.3 OpenFormula`, `BIFF8`, `PDF 1.7`) rather than commercial product names outside legal attributions in `THIRD_PARTY_NOTICES.md`.

## Local Verification Checklist

Run the full validation suite before submitting changes (or run `./scripts/build_all.sh`):

```bash
# Structural hygiene, zero-3P, and safety audit
python3 scripts/hygiene_audit.py

# Deterministic public API snapshot, SemVer plan, and crates.io publish dry-run
python3 scripts/public_api_snapshot.py --check
./scripts/run_semver_checks.sh --print-plan
./scripts/publish_crates.sh --list
./scripts/publish_crates.sh --dry-run

# Formatting, strict Clippy, strict Rustdoc, workspace tests, and doctests
cargo fmt --all -- --check
CARGO_BUILD_JOBS=2 cargo clippy --workspace --all-targets --locked -- -D warnings
CARGO_BUILD_JOBS=2 RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
CARGO_BUILD_JOBS=2 cargo test --workspace --all-targets --locked
CARGO_BUILD_JOBS=2 cargo test --workspace --doc --locked

# WASM32 check & local WebAssembly Studio verification
cargo check --workspace --target wasm32-unknown-unknown --locked
CARGO_BUILD_JOBS=2 cargo build --release -p xlsx6-cli --bin xlsx6 --locked
npm run verify:provenance
npm test
node web-demo/dev-server.mjs --check
```

If you modify Rust code affecting `xlsx6-wasm` or any tracked file in `web-demo/`, rebuild the deterministic `.wasm` and refresh `web-demo/PROVENANCE.json` **after** `cargo fmt --all`:

```bash
npm run build:wasm
npm run verify:provenance
npm test
```

## Pull Requests & Licensing

- Keep changes focused, include regression tests for bug fixes, and update documentation when public APIs or CLI flags change.
- When intentionally changing the public library API of any publishable crate, regenerate `docs/api/public-api.snapshot.txt` via `python3 scripts/public_api_snapshot.py --update` and verify SemVer compatibility via `./scripts/run_semver_checks.sh`.
- Only the 7 library facade crates (`xlsx6-grid`, `xlsx6-formula`, `xlsx6-ooxml`, `xlsx6-edit`, `xlsx6-formats`, `xlsx6-render`, `xlsx6`) are published to crates.io via `./scripts/publish_crates.sh` (`xlsx6-cli` and `xlsx6-wasm` stay `publish = false`).
- By contributing, you agree that your contributions will be dual-licensed under `MIT OR Apache-2.0` (matching [`LICENSE`](LICENSE)).
- All contributors are expected to follow the [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
