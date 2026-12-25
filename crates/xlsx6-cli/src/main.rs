#![forbid(unsafe_code)]

//! Production `xlsx6` CLI binary — zero external dependencies, `#![forbid(unsafe_code)]`, 0 `.unwrap()`.
//!
//! Subcommands:
//! - `xlsx6 eval <input.xlsx> [--cell Sheet1!A1] [--out recalculated.xlsx]`
//! - `xlsx6 inspect <input.xlsx> [--json]`
//! - `xlsx6 render <input.xlsx> --out-dir <dir> [--sheet <name>] [--dpi 144] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]`
//! - `xlsx6 pdf <input.xlsx> --out <output.pdf> [--sheet <name>] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]`
//! - `xlsx6 diff-calc <a.xlsx> <b.xlsx>`
//! - `xlsx6 verify-corpus [--manifest tests/fixtures/external/MANIFEST.sha256.tsv]`
//! - `xlsx6 explain-plan <input.xlsx> [--mem-budget-kb 32768] [--json]`
//! - `xlsx6 bench [--rows 5000]`

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use xlsx6::{
    compare_xlsx_bytes, decode_xlsx, diagnose_formula_rich, parse_ole2_streams, CellAddr,
    CellValue, CostModel, DiffOptions, FontRegistry, OoxmlError, PdfExportOptions,
    RenderPageOptions, SheetId, TrueTypeFont, WorkbookBuilder, WorkbookEngine, WorkbookRenderExt,
};

fn print_usage() {
    println!("xlsx6 — Clean-Room Pure-Rust Spreadsheet Engine CLI");
    println!();
    println!("USAGE:");
    println!("  xlsx6 eval <file.xlsx> [--cell Sheet!A1] [--out out.xlsx]");
    println!("  xlsx6 inspect <file.xlsx>");
    println!("  xlsx6 render <file.xlsx> --out-dir <dir> [--sheet <name>] [--dpi 144] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]");
    println!("  xlsx6 pdf <file.xlsx> --out <out.pdf> [--sheet <name>] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]");
    println!("  xlsx6 diff-calc <a.xlsx> <b.xlsx>");
    println!("  xlsx6 verify-corpus [--manifest <MANIFEST.sha256.tsv>]");
    println!("  xlsx6 explain-plan <file.xlsx> [--mem-budget-kb 32768] [--json]");
    println!("  xlsx6 bench [--rows 5000]");
}

fn format_cell_val(v: &CellValue) -> String {
    match v {
        CellValue::Blank => "".to_owned(),
        CellValue::Number(n) => format!("{}", n),
        CellValue::Text(s) => s.clone(),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.as_excel_str().to_owned(),
    }
}

fn load_fonts(extra_font: Option<&str>, strict_font: Option<&str>) -> Result<FontRegistry, String> {
    if let Some(sfp) = strict_font {
        let mut reg = FontRegistry::new();
        let ttf = TrueTypeFont::from_file(Path::new(sfp), 0)
            .map_err(|e| format!("failed to load --strict-font '{}': {}", sfp, e))?;
        reg.register_font(ttf);
        return Ok(reg);
    }
    let mut reg = FontRegistry::load_system_defaults();
    if let Some(fp) = extra_font {
        if let Ok(ttf) = TrueTypeFont::from_file(Path::new(fp), 0) {
            reg.register_font(ttf);
        }
    }
    Ok(reg)
}

fn cmd_eval(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("eval requires <input.xlsx>")?;
    let mut cell_query: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--cell" if i + 1 < args.len() => {
                cell_query = Some(args[i + 1].clone());
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out_path = Some(args[i + 1].clone());
                i += 2;
            }
            other => return Err(format!("unknown flag '{}'", other)),
        }
    }

    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let t0 = Instant::now();
    let mut eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;
    eng.recalculate_all();
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if let Some(q) = cell_query {
        let (sheet_name, addr_str) = match q.split_once('!') {
            Some((s, a)) => (s.trim_matches('\''), a),
            None => (
                eng.sheet_names()
                    .first()
                    .copied()
                    .ok_or("workbook has no sheets")?,
                q.as_str(),
            ),
        };
        let val = eng
            .get(sheet_name, addr_str)
            .map_err(|e| format!("get {}!{}: {}", sheet_name, addr_str, e))?;
        println!("{}!{} = {}", sheet_name, addr_str, format_cell_val(&val));
    } else {
        let stats = eng.last_query_stats();
        println!(
            "Recalculated '{}' ({} sheets) in {:.2} ms | formulas={} cse_hits={} zone_fast={} hash_probes={}",
            input,
            eng.sheet_count(),
            elapsed_ms,
            stats.formulas_evaluated,
            stats.cse_hits,
            stats.zone_stripes_fast,
            stats.hash_index_probes
        );
    }

    if let Some(op) = out_path {
        let out_bytes = eng.to_xlsx_bytes();
        fs::write(&op, out_bytes).map_err(|e| format!("write '{}': {}", op, e))?;
        println!("Wrote recalculated workbook to {}", op);
    }
    Ok(())
}

fn cmd_inspect(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("inspect requires <input.xlsx>")?;
    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;

    println!("Workbook: {} ({} bytes)", input, bytes.len());
    println!("Sheets ({}):", eng.sheet_count());
    let mut total_diags = 0usize;
    for i in 0..eng.sheet_count() {
        let sid = SheetId(i as u16);
        if let Some(sh) = eng.sheet_ref(sid) {
            let ext = sh
                .extent()
                .map(|e| {
                    format!(
                        "{}:{}",
                        CellAddr {
                            row: e.min_row,
                            col: e.min_col
                        }
                        .to_a1(),
                        CellAddr {
                            row: e.max_row,
                            col: e.max_col
                        }
                        .to_a1()
                    )
                })
                .unwrap_or_else(|| "<empty>".to_owned());
            println!(
                "  [{}] '{}' | cells={} merges={} cf_blocks={} extent={}",
                i,
                sh.name,
                sh.populated_count(),
                sh.merges.len(),
                sh.conditional_formats.len(),
                ext
            );
            if let Ok(diags) = eng.diagnose_sheet_formulas(sid) {
                for (addr, f, list) in diags {
                    for d in list {
                        if total_diags < 10 {
                            println!(
                                "      {}",
                                d.render_pretty(&f, Some(&format!("{}!{}", sh.name, addr.to_a1())))
                                    .trim_end()
                            );
                        }
                        total_diags += 1;
                    }
                }
            }
        }
    }
    let ooxml_charts = eng.preserved_ooxml_charts();
    println!(
        "Embedded OOXML charts: {} | Formula diagnostics: {}",
        ooxml_charts.len(),
        total_diags
    );
    Ok(())
}

fn cmd_render(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("render requires <input.xlsx>")?;
    let mut out_dir: Option<String> = None;
    let mut sheet_filter: Option<String> = None;
    let mut font_path: Option<String> = None;
    let mut strict_font_path: Option<String> = None;
    let mut opts = RenderPageOptions::default();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" if i + 1 < args.len() => {
                out_dir = Some(args[i + 1].clone());
                i += 2;
            }
            "--sheet" if i + 1 < args.len() => {
                sheet_filter = Some(args[i + 1].clone());
                i += 2;
            }
            "--dpi" if i + 1 < args.len() => {
                opts.dpi = args[i + 1]
                    .parse::<f64>()
                    .map_err(|_| format!("invalid --dpi '{}'", args[i + 1]))?;
                i += 2;
            }
            "--font" if i + 1 < args.len() => {
                font_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--strict-font" if i + 1 < args.len() => {
                strict_font_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--gridlines" => {
                opts.print_gridlines = Some(true);
                i += 1;
            }
            "--headings" => {
                opts.print_headings = true;
                i += 1;
            }
            "--no-hf" => {
                opts.calc_default_header_footer = false;
                i += 1;
            }
            other => return Err(format!("unknown render flag '{}'", other)),
        }
    }
    let dir = out_dir.ok_or("render requires --out-dir <dir>")?;
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir '{}': {}", dir, e))?;

    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let mut eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;
    eng.recalculate_all();

    let mut fonts = load_fonts(font_path.as_deref(), strict_font_path.as_deref())?;
    let pages = if let Some(ref sname) = sheet_filter {
        eng.render_sheet_pages(sname.as_str(), &mut fonts, &opts)
            .map_err(|e| format!("render sheet '{}': {}", sname, e))?
    } else {
        eng.render_workbook_pages(&mut fonts, &opts)
            .map_err(|e| format!("render workbook: {}", e))?
    };

    for (idx, page) in pages.iter().enumerate() {
        let out_file = PathBuf::from(&dir).join(format!("page_{:03}.png", idx + 1));
        fs::write(&out_file, page.to_png_bytes())
            .map_err(|e| format!("write '{}': {}", out_file.display(), e))?;
        println!(
            "Rendered page {} ({}x{} px, sheet='{}') -> {}",
            idx + 1,
            page.framebuffer.width,
            page.framebuffer.height,
            page.tile.sheet_name,
            out_file.display()
        );
    }
    println!(
        "Total rendered pages: {} (loaded TrueType faces: {})",
        pages.len(),
        fonts.font_count()
    );
    Ok(())
}

fn cmd_pdf(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("pdf requires <input.xlsx>")?;
    let mut out_file: Option<String> = None;
    let mut sheet_filter: Option<String> = None;
    let mut font_path: Option<String> = None;
    let mut strict_font_path: Option<String> = None;
    let mut opts = PdfExportOptions::default();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" if i + 1 < args.len() => {
                out_file = Some(args[i + 1].clone());
                i += 2;
            }
            "--sheet" if i + 1 < args.len() => {
                sheet_filter = Some(args[i + 1].clone());
                i += 2;
            }
            "--font" if i + 1 < args.len() => {
                font_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--strict-font" if i + 1 < args.len() => {
                strict_font_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--gridlines" => {
                opts.page.print_gridlines = Some(true);
                i += 1;
            }
            "--no-hf" => {
                opts.page.calc_default_header_footer = false;
                i += 1;
            }
            other => return Err(format!("unknown pdf flag '{}'", other)),
        }
    }
    let out_path = out_file.ok_or("pdf requires --out <output.pdf>")?;
    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let mut eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;
    eng.recalculate_all();

    let mut fonts = load_fonts(font_path.as_deref(), strict_font_path.as_deref())?;
    let pdf_bytes = if let Some(ref sname) = sheet_filter {
        eng.export_sheet_pdf_with_options(sname.as_str(), &mut fonts, &opts)
            .map_err(|e| format!("pdf sheet '{}': {}", sname, e))?
    } else {
        eng.export_workbook_pdf_with_options(&mut fonts, &opts)
            .map_err(|e| format!("pdf workbook: {}", e))?
    };
    fs::write(&out_path, &pdf_bytes).map_err(|e| format!("write '{}': {}", out_path, e))?;
    println!(
        "Exported PDF 1.7 ({} bytes, TrueType faces={}) -> {}",
        pdf_bytes.len(),
        fonts.font_count(),
        out_path
    );
    Ok(())
}

fn cmd_diff_calc(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("diff-calc requires <a.xlsx> <b.xlsx>".to_owned());
    }
    let a = fs::read(&args[0]).map_err(|e| format!("read '{}': {}", args[0], e))?;
    let b = fs::read(&args[1]).map_err(|e| format!("read '{}': {}", args[1], e))?;
    let report = compare_xlsx_bytes(&a, &b, &DiffOptions::default())
        .map_err(|e| format!("diff error: {:?}", e))?;
    println!(
        "Structural diff: {} mismatch(es) | exact_match={}",
        report.mismatches.len(),
        report.mismatches.is_empty()
    );
    for m in report.mismatches.iter().take(20) {
        println!("  - {:?}", m);
    }
    Ok(())
}

fn cmd_explain_plan(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("explain-plan requires <input.xlsx>")?;
    let mut json_mode = false;
    let mut cm = CostModel::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json_mode = true;
                i += 1;
            }
            "--mem-budget-kb" if i + 1 < args.len() => {
                let kb = args[i + 1]
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --mem-budget-kb '{}'", args[i + 1]))?;
                cm.memory_budget_bytes = kb.saturating_mul(1024);
                i += 2;
            }
            other => return Err(format!("unknown explain-plan flag '{}'", other)),
        }
    }
    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;
    let plan = eng.explain_calc_plan_with_cost_model(cm);
    if json_mode {
        println!("{}", plan.explain_json());
    } else {
        println!("{}", plan.explain_text());
    }
    Ok(())
}

fn cmd_verify_corpus(args: &[String]) -> Result<(), String> {
    let mut manifest = PathBuf::from("tests/fixtures/external/MANIFEST.sha256.tsv");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--manifest" && i + 1 < args.len() {
            manifest = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            return Err(format!("unknown verify-corpus flag '{}'", args[i]));
        }
    }
    let base_dir = manifest
        .parent()
        .ok_or("manifest has no parent directory")?;
    let text = fs::read_to_string(&manifest)
        .map_err(|e| format!("read manifest '{}': {}", manifest.display(), e))?;

    let mut total = 0usize;
    let mut ok_xlsx = 0usize;
    let mut ok_xls = 0usize;
    let mut ole2_enc = 0usize;
    let mut matched_f = 0usize;
    let mut total_f = 0usize;
    let mut name_errs = 0usize;

    for line in text.lines().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 6 {
            continue;
        }
        let rel = cols[0];
        let bytes =
            fs::read(base_dir.join(rel)).map_err(|e| format!("read fixture '{}': {}", rel, e))?;
        total += 1;

        if rel.ends_with(".xls") {
            if parse_ole2_streams(&bytes).is_ok() {
                ok_xls += 1;
            }
            continue;
        }
        match decode_xlsx(&bytes) {
            Ok(pkg) => {
                ok_xlsx += 1;
                if let Ok(mut eng) = WorkbookEngine::from_xlsx_bytes(&bytes) {
                    eng.recalculate_all();
                    for (si, sheet) in pkg.sheets.iter().enumerate() {
                        let Some(ext) = sheet.extent() else { continue };
                        for (addr, cell) in sheet.iter_populated_in_rect(
                            ext.min_row,
                            ext.min_col,
                            ext.max_row,
                            ext.max_col,
                        ) {
                            if cell.raw_formula.is_none() {
                                continue;
                            }
                            if matches!(cell.value, CellValue::Blank)
                                && !cols[5].contains("calc_tests")
                            {
                                continue;
                            }
                            total_f += 1;
                            let actual = eng.get(si, addr).unwrap_or(CellValue::Blank);
                            let eq = match (&cell.value, &actual) {
                                (CellValue::Number(a), CellValue::Number(b)) => {
                                    let d = (a - b).abs();
                                    let sc = a.abs().max(b.abs()).max(1.0);
                                    d <= 1e-6 * sc || d <= 1e-9
                                }
                                (CellValue::Blank, CellValue::Number(n))
                                | (CellValue::Number(n), CellValue::Blank) => n.abs() <= 1e-12,
                                _ => cell.value == actual,
                            };
                            if eq {
                                matched_f += 1;
                            } else if matches!(actual, CellValue::Error(xlsx6::CalcError::Name)) {
                                name_errs += 1;
                            }
                        }
                    }
                }
            }
            Err(OoxmlError::EncryptedOle2Container | OoxmlError::LegacyBiffXlsContainer) => {
                ole2_enc += 1;
            }
            Err(_) => {}
        }
    }

    let pct = if total_f > 0 {
        (matched_f as f64 / total_f as f64) * 100.0
    } else {
        100.0
    };
    println!(
        "Corpus verified: total={} (.xlsx/.xlsm={} .xls={} ole2_enc={}) | formulas={}/{} ({:.2}%) | #NAME?={}",
        total, ok_xlsx, ok_xls, ole2_enc, matched_f, total_f, pct, name_errs
    );
    Ok(())
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let mut rows = 5_000usize;
    if args.len() >= 2 && args[0] == "--rows" {
        rows = args[1]
            .parse::<usize>()
            .map_err(|_| format!("invalid --rows '{}'", args[1]))?;
    }

    let mut b = WorkbookBuilder::new("Bench");
    for r in 1..=rows {
        b = b
            .cell((r as u32, 1), r as f64)
            .map_err(|e| e.to_string())?
            .cell((r as u32, 2), (r as f64) * 1.25)
            .map_err(|e| e.to_string())?;
    }
    let mut eng = b.build();

    for q in 1..=100u32 {
        let target = ((q as usize * 37) % rows) + 1;
        let f = format!("=XLOOKUP({}, $A$1:$A${}, $B$1:$B${})", target, rows, rows);
        eng.set("Bench", (q, 3), f.as_str())
            .map_err(|e| e.to_string())?;
    }
    for q in 1..=20u32 {
        eng.set("Bench", (q, 4), "=SUM(A:A)")
            .map_err(|e| e.to_string())?;
    }

    let t0 = Instant::now();
    eng.recalculate_all();
    let elapsed_us = t0.elapsed().as_micros();
    let stats = eng.last_query_stats();
    let plan = eng.explain_calc_plan();
    let diags = diagnose_formula_rich("=XLOKUP(A1, A:A, B:B)");

    println!(
        "Bench (rows={}): recalc={} us | formulas={} cse_hits={} zone_fast={} rh_builds={} rh_probes={} | est_speedup={:.1}x | diag_suggestions={}",
        rows,
        elapsed_us,
        stats.formulas_evaluated,
        stats.cse_hits,
        stats.zone_stripes_fast,
        stats.hash_index_builds,
        stats.hash_index_probes,
        plan.estimated_speedup(),
        diags.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return ExitCode::SUCCESS;
    }
    let res = match args[1].as_str() {
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        "eval" => cmd_eval(&args[2..]),
        "inspect" => cmd_inspect(&args[2..]),
        "render" => cmd_render(&args[2..]),
        "pdf" => cmd_pdf(&args[2..]),
        "diff-calc" => cmd_diff_calc(&args[2..]),
        "verify-corpus" => cmd_verify_corpus(&args[2..]),
        "explain-plan" => cmd_explain_plan(&args[2..]),
        "bench" => cmd_bench(&args[2..]),
        other => Err(format!(
            "unknown subcommand '{}' (run `xlsx6 --help`)",
            other
        )),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {}", msg);
            ExitCode::FAILURE
        }
    }
}
