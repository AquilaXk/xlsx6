#![forbid(unsafe_code)]

//! Pure-Rust zero-dependency benchmark harness (`cargo bench --workspace --locked`)
//! exercising `HierBitTree64`, `RobinHoodLookupIndex`, `CalcQueryOptimizer`, formula evaluation,
//! OOXML streaming SAX parsing, and TrueType page rendering.

use std::io::Cursor;
use std::time::Instant;

use xlsx6::{
    CellAddr, CellValue, FontRegistry, Formula, HierBitTree64, LookupKey, RenderPageOptions,
    RobinHoodLookupIndex, SparseSheet, StoredCell, StreamingSaxLimits, StreamingSheetReader,
    StyleId, WorkbookBuilder, WorkbookRenderExt,
};

fn bench_run(name: &str, iters: usize, mut f: impl FnMut()) {
    // Warmup
    f();
    let t0 = Instant::now();
    for _ in 0..iters {
        f();
    }
    let elapsed_us = t0.elapsed().as_micros();
    let per_iter_us = (elapsed_us as f64) / (iters.max(1) as f64);
    println!(
        "bench {:<36} | iters={:<4} | total={:>8} us | mean={:>8.2} us/iter",
        name, iters, elapsed_us, per_iter_us
    );
}

fn main() {
    println!("=== xlsx6 Pure-Rust Engine Benchmarks ===");

    // 1. HierBitTree64 sparse row indexing & range scan
    bench_run("hier_bit_tree64_insert_scan_10k", 20, || {
        let mut tree = HierBitTree64::new();
        for i in 0..10_000u32 {
            tree.insert((i * 97 % 1_048_575) + 1);
        }
        let count = tree.count_in_range(1, 1_048_576);
        assert!(count >= 9_000);
    });

    // 2. RobinHoodLookupIndex build + 10,000 exact lookups
    let mut sheet = SparseSheet::new("RH");
    for r in 1..=10_000u32 {
        sheet.set_cell(
            CellAddr::new(r, 1).expect("valid"),
            StoredCell {
                raw_formula: None,
                value: CellValue::Number((r as f64) * 3.0),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }
    let rh = RobinHoodLookupIndex::build_from_sheet_col(&sheet, 1, 1, 10_000);
    bench_run("robin_hood_lookup_10k_probes", 20, || {
        let mut hits = 0usize;
        for r in 1..=10_000u32 {
            if let Some(k) = LookupKey::from_cell_value(&CellValue::Number((r as f64) * 3.0)) {
                if rh.get_first(&k).is_some() {
                    hits += 1;
                }
            }
        }
        assert_eq!(hits, 10_000);
    });

    // 3. CalcQueryOptimizer + Formula evaluation (5k rows + 100 XLOOKUP + 20 SUM(A:A))
    let mut builder = WorkbookBuilder::new("Bench");
    for r in 1..=5_000u32 {
        builder = builder
            .cell((r, 1), r as f64)
            .expect("cell A")
            .cell((r, 2), (r as f64) * 1.25)
            .expect("cell B");
    }
    let mut wb = builder.build();
    for q in 1..=100u32 {
        let target = ((q * 37) % 5_000) + 1;
        let f = format!("=XLOOKUP({target},$A$1:$A$5000,$B$1:$B$5000)");
        wb.set("Bench", (q, 3), Formula(f.as_str()))
            .expect("xlookup");
    }
    for q in 1..=20u32 {
        wb.set("Bench", (q, 4), Formula("=SUM(A:A)")).expect("sum");
    }
    bench_run("calc_query_optimizer_plan_and_recalc", 5, || {
        let plan = wb.explain_calc_plan();
        assert!(plan.estimated_speedup() >= 1.0);
        wb.recalculate_all();
    });

    // 4. OOXML encode + Streaming SAX parse
    let xlsx_bytes = wb.to_xlsx_bytes();
    let zip_parts = xlsx6::ooxml::read_opc_zip(&xlsx_bytes).expect("zip parts");
    let sheet1_xml = zip_parts
        .get("xl/worksheets/sheet1.xml")
        .expect("sheet1.xml")
        .clone();
    bench_run("ooxml_streaming_sax_5k_rows", 5, || {
        let mut reader = StreamingSheetReader::new(
            Cursor::new(sheet1_xml.as_slice()),
            None,
            StreamingSaxLimits::default(),
        );
        let mut cells = 0usize;
        while let Some(row) = reader.next_row().expect("sax row") {
            cells += row.cells.len();
        }
        assert!(cells >= 10_000);
    });

    // 5. TrueType page render at 96 DPI
    let mut small = WorkbookBuilder::new("Render")
        .header_row("A1", &["Region", "Q1", "Q2", "Total"], None)
        .expect("hdr")
        .cell("A2", "Seoul")
        .expect("a2")
        .cell("B2", 1200.0)
        .expect("b2")
        .cell("C2", 1450.0)
        .expect("c2")
        .cell("D2", Formula("=SUM(B2:C2)"))
        .expect("d2")
        .build();
    let mut fonts = FontRegistry::load_system_defaults();
    let opts = RenderPageOptions {
        dpi: 96.0,
        max_pages_per_sheet: 1,
        ..RenderPageOptions::default()
    };
    bench_run("truetype_render_sheet_page_96dpi", 5, || {
        let pages = small
            .render_sheet_pages("Render", &mut fonts, &opts)
            .expect("render ok");
        assert_eq!(pages.len(), 1);
    });
}
