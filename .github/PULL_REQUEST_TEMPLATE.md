## Summary

- Describe what changed and why.

## Verification

- [ ] `python3 scripts/cleanroom_audit.py` passes (0 external deps, 0 `unsafe`, 0 forbidden brand strings)
- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings` passes
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` passes
- [ ] `cargo test --workspace --locked` passes
- [ ] If `crates/xlsx6-wasm` or `web-demo/` changed: rebuilt deterministic `xlsx6_wasm.wasm` after `cargo fmt`, updated `web-demo/PROVENANCE.json`, and verified `npm run verify:provenance`, `npm test`, `npm run pack:check`, and `node web-demo/dev-server.mjs --check`
