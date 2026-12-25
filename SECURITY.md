# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.1.x` / `main` | Yes |

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Instead, report vulnerabilities privately via GitHub Security Advisories on this repository (`Security > Advisories > Report a vulnerability`). Include:

- Affected crate, CLI subcommand, or `@aquilaxk/xlsx6-wasm` module
- Minimal reproduction input (`.xlsx`, `.xlsm`, `.xls`, `.ods`, `.csv`, formula string, or RPC message)
- Observed behavior and security impact (e.g., memory exhaustion, panic/DoS, bypass of sandbox/origin check, path traversal)
- Suggested fix or mitigation, if available

We aim to acknowledge reports within 72 hours and provide a coordinated fix and advisory timeline once reproduced.

## Security Design & Fail-Closed Invariants

`xlsx6` is designed to process untrusted spreadsheet documents Fail-Closed:

- **Memory safety**: `#![forbid(unsafe_code)]` across all workspace crates (`0` `unsafe` blocks, `0` non-test `.unwrap()`).
- **Zero third-party Cargo supply chain**: `0` external crates in `Cargo.lock` (enforced by `deny.toml`, CI lockfile verification, Trivy, and Semgrep).
- **Archive & XML hardening**:
  - ZIP64 entry count, uncompressed byte ceiling (`128 MiB` per entry / `512 MiB` per archive), and compression ratio cap (`200:1`) to block ZIP bombs.
  - Rejection of path-traversal entries (`../`), duplicate archive entry names, excessive XML nesting depth, and `<!DOCTYPE` / `<!ENTITY` XML External Entity (XXE) declarations across OOXML, ODS, and streaming SAX paths.
  - Unauthenticated OOXML decoding rejects OLE2 encrypted containers Fail-Closed.
- **WASM & browser embed boundary**:
  - `64 MiB` hard ceiling on transferable binary and JSON staging buffers.
  - Strict origin validation (`isUsableParentOrigin`) on `MessagePort` embed handshakes.
  - Deterministic `--remap-path-prefix` builds with zero host-path leakage and SHA-256 `PROVENANCE.json` verification.
  - Content-Security-Policy (`default-src 'self'`, `object-src 'none'`, `base-uri 'none'`) on the local Studio server.
