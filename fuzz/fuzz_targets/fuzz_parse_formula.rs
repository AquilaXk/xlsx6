#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use xlsx6_formula::{diagnose_formula_rich, evaluate_expr, parse_formula};
use xlsx6_grid::SparseSheet;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = diagnose_formula_rich(src);
        if let Ok(expr) = parse_formula(src) {
            let empty = SparseSheet::new("Fuzz");
            let _ = evaluate_expr(&expr, &empty);
        }
    }
});
