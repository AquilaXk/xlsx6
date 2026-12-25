#![no_main]
#![forbid(unsafe_code)]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use xlsx6_ooxml::{StreamingSaxLimits, StreamingSheetReader};
use xlsx6_render::parse_drawing_xml;

fuzz_target!(|data: &[u8]| {
    let mut reader = StreamingSheetReader::new(Cursor::new(data), None, StreamingSaxLimits::default());
    let mut count = 0usize;
    while count < 256 {
        match reader.next_row() {
            Ok(Some(_)) => count += 1,
            _ => break,
        }
    }
    if let Ok(xml) = std::str::from_utf8(data) {
        let _ = parse_drawing_xml(xml);
    }
});
