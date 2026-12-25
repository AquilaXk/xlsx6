#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use xlsx6_edit::WorkbookEngine;
use xlsx6_formats::{inspect_ole2_offcrypto, WorkbookFormatsExt};

fuzz_target!(|data: &[u8]| {
    let _ = inspect_ole2_offcrypto(data);
    let _ = WorkbookEngine::from_biff8_xls_bytes(data);
});
