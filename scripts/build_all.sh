#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "[1/6] Running hygiene audit, rustfmt, clippy, rustdoc, and workspace tests..."
python3 scripts/hygiene_audit.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --workspace --all-targets --locked
cargo test --workspace --doc --locked

echo "[2/6] Building native release CLI (xlsx6)..."
cargo build --release -p xlsx6-cli --bin xlsx6 --locked

echo "[3/6] Running self-contained CLI visual & determinism gate..."
TMP_OUT="$(mktemp -d)"
trap 'rm -rf "$TMP_OUT"' EXIT
./target/release/xlsx6 init-sample -o "$TMP_OUT/sample.xlsx"
./target/release/xlsx6 validate "$TMP_OUT/sample.xlsx" --json
./target/release/xlsx6 eval "$TMP_OUT/sample.xlsx" --out "$TMP_OUT/roundtrip.xlsx"
./target/release/xlsx6 render "$TMP_OUT/sample.xlsx" --out-dir "$TMP_OUT/png_a" --sheet Q4_Summary --dpi 96
./target/release/xlsx6 render "$TMP_OUT/roundtrip.xlsx" --out-dir "$TMP_OUT/png_b" --sheet Q4_Summary --dpi 96
./target/release/xlsx6 render-diff "$TMP_OUT/png_a/page_001.png" "$TMP_OUT/png_b/page_001.png" --threshold 2.0
./target/release/xlsx6 export-svg "$TMP_OUT/sample.xlsx" --out-dir "$TMP_OUT/svg" --sheet Q4_Summary
./target/release/xlsx6 pdf "$TMP_OUT/sample.xlsx" --out "$TMP_OUT/out1.pdf"
./target/release/xlsx6 pdf "$TMP_OUT/sample.xlsx" --out "$TMP_OUT/out2.pdf"
cmp -s "$TMP_OUT/out1.pdf" "$TMP_OUT/out2.pdf"

echo "[4/6] Checking wasm32-unknown-unknown workspace compilation..."
cargo check --workspace --target wasm32-unknown-unknown --locked

echo "[5/6] Verifying committed WASM provenance & running Node/WASM/0-LSB parity suite..."
npm run verify:provenance
npm test
node web-demo/dev-server.mjs --check

echo "[6/6] Checking npm tarball packaging..."
npm run pack:check

echo "ALL_BUILDS_AND_TESTS_PASSED"
