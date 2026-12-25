# `xlsx6` Coverage-Guided Fuzzing (`cargo-fuzz`)

This isolated crate (`exclude = ["fuzz"]` in the root `Cargo.toml`) provides 7 `#![forbid(unsafe_code)]` libFuzzer targets covering every untrusted input parser boundary without adding any third-party crate to the root workspace `Cargo.lock`.

## Targets

| Target | Parser Surface |
| --- | --- |
| `fuzz_decode_xlsx` | OOXML ZIP64/OPC container, XML reader, styles/worksheets, re-encode |
| `fuzz_parse_formula` | Pratt formula parser, diagnostics, safe evaluation on empty sheet |
| `fuzz_decode_biff8_xls` | OLE2 CFB container, BIFF8 `.xls` stream, `MS-OFFCRYPTO` inspector |
| `fuzz_decode_ods` | OpenDocument `.ods` core and styled codecs, OpenFormula translator |
| `fuzz_decode_csv` | RFC 4180 CSV parser, UTF-8/BOM/CP949 decoder |
| `fuzz_parse_ttf` | TrueType SFNT parser, OpenType GSUB/GPOS shaping tables, PNG decoder |
| `fuzz_streaming_sax` | Streaming SAX worksheet reader and DrawingML anchor parser |

## Running Locally

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
cargo +nightly fuzz run fuzz_decode_xlsx -- -max_total_time=30
```
