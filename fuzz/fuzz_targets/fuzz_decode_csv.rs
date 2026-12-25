#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use xlsx6_edit::WorkbookEngine;
use xlsx6_formats::{decode_cp949, WorkbookFormatsExt};

fuzz_target!(|data: &[u8]| {
    let _ = decode_cp949(data);
    let _ = WorkbookEngine::from_csv_bytes("Fuzz", data, ',', None);
});
