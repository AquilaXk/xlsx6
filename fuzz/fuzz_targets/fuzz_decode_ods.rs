#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use xlsx6_edit::WorkbookEngine;
use xlsx6_formats::{import_ods_styled_bytes, WorkbookFormatsExt};

fuzz_target!(|data: &[u8]| {
    let _ = WorkbookEngine::from_ods_bytes(data);
    let _ = import_ods_styled_bytes(data);
});
