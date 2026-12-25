#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use xlsx6_render::{decode_png_to_rgba, OpenTypeShapingTables, TrueTypeFont};

fuzz_target!(|data: &[u8]| {
    if let Ok(font) = TrueTypeFont::from_bytes(data.to_vec(), 0) {
        let _ = OpenTypeShapingTables::parse_from_font(&font);
    }
    let _ = decode_png_to_rgba(data);
});
