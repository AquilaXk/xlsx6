#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use xlsx6_ooxml::{decode_xlsx, encode_xlsx_package};

fuzz_target!(|data: &[u8]| {
    if let Ok(pkg) = decode_xlsx(data) {
        let _ = encode_xlsx_package(&pkg);
    }
});
