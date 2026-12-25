#![forbid(unsafe_code)]

use std::env;
use std::fs;
use xlsx6_edit::WorkbookEngine;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: roundtrip_cli <input_deflated.xlsx> <output_xlsx6.xlsx>");
        std::process::exit(2);
    }
    let raw = fs::read(&args[1]).expect("failed to read input xlsx");
    let mut eng = WorkbookEngine::from_xlsx_bytes(&raw).expect("failed to decode external xlsx");
    eng.recalculate_all();
    let out = eng.to_xlsx_bytes();
    fs::write(&args[2], &out).expect("failed to write roundtrip xlsx");
    println!(
        "Round-tripped {} ({} B) -> {} ({} B), stats={:?}",
        args[1],
        raw.len(),
        args[2],
        out.len(),
        eng.last_query_stats()
    );
}
