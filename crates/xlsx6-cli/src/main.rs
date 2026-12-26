#![forbid(unsafe_code)]

//! Production `xlsx6` CLI binary — zero external dependencies, `#![forbid(unsafe_code)]`, 0 `.unwrap()`.
//!
//! Subcommands:
//! - `xlsx6 init-sample -o <out.xlsx>`
//! - `xlsx6 validate <input.xlsx> [--json]`
//! - `xlsx6 eval <input.xlsx> [--set Sheet1!A1=VALUE]... [--cell Sheet1!A1] [--out recalculated.xlsx]`
//! - `xlsx6 inspect <input.xlsx>`
//! - `xlsx6 render <input.xlsx> --out-dir <dir> [--sheet <name>] [--dpi 144] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]`
//! - `xlsx6 export-svg <input.xlsx> (--out-dir <dir> | -o <out.svg>) [--sheet <name>] [--gridlines] [--headings]`
//! - `xlsx6 render-diff <a.png> <b.png> [--threshold <pct>] [--diff-out <out.png>]`
//! - `xlsx6 pdf <input.xlsx> --out <output.pdf> [--sheet <name>] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]`
//! - `xlsx6 diff-calc <a.xlsx> <b.xlsx>`
//! - `xlsx6 verify-corpus [--manifest tests/fixtures/external/MANIFEST.sha256.tsv]`
//! - `xlsx6 explain-plan <input.xlsx> [--mem-budget-kb 32768] [--json]`
//! - `xlsx6 bench [--rows 5000] [--json]`

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use xlsx6::edit::{ChartAxisSpec, ChartKind, ChartSeriesSpec, ChartSpec, LegendPlacement};
use xlsx6::{
    compare_xlsx_bytes, decode_png_to_rgba, decode_xlsx, diagnose_formula_rich, encode_rgba_to_png,
    parse_ole2_streams, BorderKind, CellAddr, CellNote, CellRect, CellValue, CfRule, CfRuleKind,
    Cfvo, ColorSpec, ConditionalFormattingBlock, CostModel, DataBarAxisPosition, DataBarSpec,
    DiffOptions, FontRegistry, HAlign, IconSetKind, IconSetSpec, OoxmlError, PdfExportOptions,
    RenderPageOptions, SheetId, Sqref, Style, TrueTypeFont, WorkbookBuilder, WorkbookEngine,
    WorkbookRenderExt,
};

struct CliFailure {
    code: u8,
    message: Option<String>,
}

impl CliFailure {
    fn runtime(msg: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: Some(msg.into()),
        }
    }

    fn gate_silent() -> Self {
        Self {
            code: 2,
            message: None,
        }
    }

    fn gate(msg: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: Some(msg.into()),
        }
    }
}

impl From<String> for CliFailure {
    fn from(s: String) -> Self {
        Self::runtime(s)
    }
}

impl From<&str> for CliFailure {
    fn from(s: &str) -> Self {
        Self::runtime(s)
    }
}

fn print_usage() {
    println!("xlsx6 — Pure-Rust Spreadsheet Engine CLI");
    println!();
    println!("USAGE:");
    println!("  xlsx6 init-sample -o <out.xlsx>");
    println!("  xlsx6 validate <file.xlsx> [--json]");
    println!("  xlsx6 eval <file.xlsx> [--set Sheet!A1=VAL]... [--cell Sheet!A1] [--out out.xlsx]");
    println!("  xlsx6 inspect <file.xlsx>");
    println!("  xlsx6 render <file.xlsx> --out-dir <dir> [--sheet <name>] [--dpi 144] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]");
    println!("  xlsx6 export-svg <file.xlsx> (--out-dir <dir> | -o <out.svg>) [--sheet <name>] [--gridlines] [--headings]");
    println!("  xlsx6 render-diff <a.png> <b.png> [--threshold <pct>] [--diff-out <out.png>]");
    println!("  xlsx6 pdf <file.xlsx> --out <out.pdf> [--sheet <name>] [--font <ttf>] [--strict-font <ttf>] [--gridlines] [--no-hf]");
    println!("  xlsx6 diff-calc <a.xlsx> <b.xlsx>");
    println!("  xlsx6 verify-corpus [--manifest <MANIFEST.sha256.tsv>]");
    println!("  xlsx6 explain-plan <file.xlsx> [--mem-budget-kb 32768] [--json]");
    println!("  xlsx6 bench [--rows 5000] [--json]");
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

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

fn load_fonts(
    extra_font: Option<&str>,
    strict_font: Option<&str>,
) -> Result<FontRegistry, CliFailure> {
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

fn build_rich_sample_workbook() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new("Q4_Summary");
    let s0 = SheetId(0);
    let _ = wb.set_freeze_panes(s0, "A2");
    wb.set_col_width(s0, 1, 1, 18.0);
    wb.set_col_width(s0, 2, 4, 13.0);
    wb.set_col_width(s0, 5, 5, 14.0);
    wb.set_row_height(s0, 1, 22.0);

    let hdr_st = Style::new()
        .bold()
        .fill("#0F172A")
        .color("#F8FAFC")
        .align_center()
        .border_top_bottom(BorderKind::Thin, "#0F172A", BorderKind::Medium, "#1E293B");
    let label_st = Style::new().bold().color("#0F172A");
    let num_st = Style::new().num_fmt("#,##0").align_h(HAlign::Right);
    let pct_st = Style::new().num_fmt("0.0%").align_h(HAlign::Right);
    let delta_st = Style::new()
        .num_fmt("+#,##0;-#,##0;0")
        .align_h(HAlign::Right);
    let total_lbl = Style::new().bold().fill("#F1F5F9").border_top_bottom(
        BorderKind::Thin,
        "#334155",
        BorderKind::Double,
        "#0F172A",
    );
    let total_num = Style::new()
        .bold()
        .num_fmt("#,##0")
        .fill("#F1F5F9")
        .align_h(HAlign::Right)
        .border_top_bottom(BorderKind::Thin, "#334155", BorderKind::Double, "#0F172A");
    let total_pct = Style::new()
        .bold()
        .num_fmt("0.0%")
        .fill("#F1F5F9")
        .align_h(HAlign::Right)
        .border_top_bottom(BorderKind::Thin, "#334155", BorderKind::Double, "#0F172A");
    let kpi_lbl = Style::new().bold().fill("#F8FAFC").color("#334155");
    let kpi_val = Style::new()
        .bold()
        .num_fmt("#,##0.00")
        .fill("#ECFDF5")
        .color("#047857")
        .align_h(HAlign::Right)
        .border_all(BorderKind::Thin, "#10B981");

    let headers = ["Category", "Q3_Actual", "Q4_Actual", "Delta", "Share"];
    for (idx, h) in headers.iter().enumerate() {
        let _ = wb.set_styled(
            s0,
            CellAddr {
                row: 1,
                col: (idx + 1) as u16,
            },
            *h,
            &hdr_st,
        );
    }

    let items: [(&str, f64, f64); 4] = [
        ("Core Engine R&D", 3800.0, 4200.0),
        ("Parser & DAG", 2950.0, 3150.0),
        ("OOXML Streaming", 2600.0, 2850.0),
        ("Rendering QA", 1950.0, 1800.0),
    ];
    for (idx, (cat, q3, q4)) in items.iter().enumerate() {
        let r = (idx + 2) as u32;
        let _ = wb.set_styled(s0, CellAddr { row: r, col: 1 }, *cat, &label_st);
        let _ = wb.set_styled(s0, CellAddr { row: r, col: 2 }, *q3, &num_st);
        let _ = wb.set_styled(s0, CellAddr { row: r, col: 3 }, *q4, &num_st);
        let _ = wb.set_styled(
            s0,
            CellAddr { row: r, col: 4 },
            format!("=C{}-B{}", r, r),
            &delta_st,
        );
        let _ = wb.set_styled(
            s0,
            CellAddr { row: r, col: 5 },
            format!("=C{}/$C$6", r),
            &pct_st,
        );
    }

    let _ = wb.set_styled(s0, CellAddr { row: 6, col: 1 }, "Total", &total_lbl);
    let _ = wb.set_styled(s0, CellAddr { row: 6, col: 2 }, "=SUM(B2:B5)", &total_num);
    let _ = wb.set_styled(s0, CellAddr { row: 6, col: 3 }, "=SUM(C2:C5)", &total_num);
    let _ = wb.set_styled(s0, CellAddr { row: 6, col: 4 }, "=SUM(D2:D5)", &total_num);
    let _ = wb.set_styled(s0, CellAddr { row: 6, col: 5 }, "=SUM(E2:E5)", &total_pct);

    let _ = wb.set_styled(s0, CellAddr { row: 8, col: 1 }, "Average_Q4", &kpi_lbl);
    let _ = wb.set_styled(s0, CellAddr { row: 8, col: 2 }, "=AVERAGE(C2:C5)", &kpi_val);
    let _ = wb.set_styled(s0, CellAddr { row: 9, col: 1 }, "Tax_Adjusted", &kpi_lbl);
    let _ = wb.set_styled(
        s0,
        CellAddr { row: 9, col: 2 },
        "=ROUND(C6*1.1,2)",
        &kpi_val,
    );
    let _ = wb.set_styled(s0, CellAddr { row: 10, col: 1 }, "Budget_Gate", &kpi_lbl);
    let _ = wb.set_styled(
        s0,
        CellAddr { row: 10, col: 2 },
        "=IF(C6>=10000,\"APPROVED\",\"REVIEW\")",
        &Style::new()
            .bold()
            .align_center()
            .fill("#DBEAFE")
            .color("#1D4ED8")
            .border_all(BorderKind::Dashed, "#3B82F6"),
    );
    let _ = wb.set_styled(s0, CellAddr { row: 11, col: 1 }, "Peak_Q4", &kpi_lbl);
    let _ = wb.set_styled(s0, CellAddr { row: 11, col: 2 }, "=MAX(C2:C5)", &kpi_val);

    let mut db = DataBarSpec::new(Cfvo::min(), Cfvo::max(), ColorSpec::Argb(0xFF3B_82F6));
    db.negative_fill_color = Some(ColorSpec::Argb(0xFFEF_4444));
    db.border_color = Some(ColorSpec::Argb(0xFF1D_4ED8));
    db.axis_position = DataBarAxisPosition::Midpoint;
    db.axis_color = Some(ColorSpec::Argb(0xFF64_748B));
    let _ = wb.add_conditional_formatting(
        s0,
        ConditionalFormattingBlock::new(
            Sqref::single(CellRect {
                min_row: 2,
                min_col: 4,
                max_row: 5,
                max_col: 4,
            }),
            vec![CfRule::new(1, CfRuleKind::DataBar(db), None)],
        ),
    );

    let icons = IconSetSpec::default_for(IconSetKind::Arrows3);
    let _ = wb.add_conditional_formatting(
        s0,
        ConditionalFormattingBlock::new(
            Sqref::single(CellRect {
                min_row: 2,
                min_col: 5,
                max_row: 5,
                max_col: 5,
            }),
            vec![CfRule::new(2, CfRuleKind::IconSet(icons), None)],
        ),
    );

    let _ = wb.set_cell_note(
        s0,
        CellAddr { row: 6, col: 3 },
        CellNote::plain("Audit", "Consolidated Q4 budget verified via xlsx6"),
    );

    let _ = wb.upsert_chart(ChartSpec {
        id: "chart_q3_q4".to_owned(),
        title: Some("Q3 vs Q4 Budget by Category".to_owned()),
        kind: ChartKind::BarClustered,
        anchor_sheet: s0,
        anchor_rect: CellRect {
            min_row: 13,
            min_col: 1,
            max_row: 23,
            max_col: 5,
        },
        width_px: 460.0,
        height_px: 230.0,
        x_axis: ChartAxisSpec::default(),
        y_axis: ChartAxisSpec::default(),
        legend: LegendPlacement::Bottom,
        series: vec![
            ChartSeriesSpec {
                name: "Q3_Actual".to_owned(),
                categories_range: Some((
                    s0,
                    CellRect {
                        min_row: 2,
                        min_col: 1,
                        max_row: 5,
                        max_col: 1,
                    },
                )),
                values_range: (
                    s0,
                    CellRect {
                        min_row: 2,
                        min_col: 2,
                        max_row: 5,
                        max_col: 2,
                    },
                ),
                x_values_range: None,
                color: Some(ColorSpec::Argb(0xFF25_63EB)),
                show_data_labels: false,
                trendline: None,
            },
            ChartSeriesSpec {
                name: "Q4_Actual".to_owned(),
                categories_range: Some((
                    s0,
                    CellRect {
                        min_row: 2,
                        min_col: 1,
                        max_row: 5,
                        max_col: 1,
                    },
                )),
                values_range: (
                    s0,
                    CellRect {
                        min_row: 2,
                        min_col: 3,
                        max_row: 5,
                        max_col: 3,
                    },
                ),
                x_values_range: None,
                color: Some(ColorSpec::Argb(0xFF10_B981)),
                show_data_labels: false,
                trendline: None,
            },
        ],
    });

    // Second sheet demonstrating cross-sheet lookup and currency conversion
    let s1 = wb.add_sheet("FX_Summary");
    wb.set_col_width(s1, 1, 3, 15.0);
    let _ = wb.set_styled(s1, CellAddr { row: 1, col: 1 }, "Currency", &hdr_st);
    let _ = wb.set_styled(s1, CellAddr { row: 1, col: 2 }, "Rate_Per_USD", &hdr_st);
    let _ = wb.set_styled(s1, CellAddr { row: 1, col: 3 }, "Q4_Converted", &hdr_st);
    let rate_st = Style::new().num_fmt("0.00").align_h(HAlign::Right);
    for (idx, (ccy, rate)) in [("KRW", 1385.0), ("JPY", 152.4), ("EUR", 0.92)]
        .iter()
        .enumerate()
    {
        let r = (idx + 2) as u32;
        let _ = wb.set_styled(s1, CellAddr { row: r, col: 1 }, *ccy, &label_st);
        let _ = wb.set_styled(s1, CellAddr { row: r, col: 2 }, *rate, &rate_st);
        let _ = wb.set_styled(
            s1,
            CellAddr { row: r, col: 3 },
            format!("=ROUND(Q4_Summary!$C$6*B{},2)", r),
            &num_st,
        );
    }

    wb.recalculate_all();
    wb.clear_undo_history();
    wb
}

fn cmd_init_sample(args: &[String]) -> Result<(), CliFailure> {
    let mut out_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" if i + 1 < args.len() => {
                out_path = Some(args[i + 1].clone());
                i += 2;
            }
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown init-sample flag '{}'",
                    other
                )))
            }
        }
    }
    let out = out_path.ok_or("init-sample requires -o <out.xlsx>")?;
    if let Some(parent) = Path::new(&out).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir '{}': {}", parent.display(), e))?;
        }
    }
    let wb = build_rich_sample_workbook();
    let bytes = wb.to_xlsx_bytes();
    fs::write(&out, &bytes).map_err(|e| format!("write '{}': {}", out, e))?;
    println!(
        "Wrote sample workbook ({} bytes, {} sheets, {} chart(s)) -> {}",
        bytes.len(),
        wb.sheet_count(),
        wb.charts().len(),
        out
    );
    Ok(())
}

fn cmd_validate(args: &[String]) -> Result<(), CliFailure> {
    let input = args.first().ok_or("validate requires <input.xlsx>")?;
    let mut json_mode = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json_mode = true;
                i += 1;
            }
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown validate flag '{}'",
                    other
                )))
            }
        }
    }

    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    if let Err(err) = decode_xlsx(&bytes) {
        if json_mode {
            println!(
                "{{\"valid\":false,\"file\":\"{}\",\"bytes\":{},\"error\":\"{}\"}}",
                json_escape(input),
                bytes.len(),
                json_escape(&format!("{:?}", err))
            );
            return Err(CliFailure::gate_silent());
        }
        return Err(CliFailure::gate(format!(
            "validation failed for '{}': {:?}",
            input, err
        )));
    }

    let mut eng = match WorkbookEngine::from_xlsx_bytes(&bytes) {
        Ok(e) => e,
        Err(err) => {
            if json_mode {
                println!(
                    "{{\"valid\":false,\"file\":\"{}\",\"bytes\":{},\"error\":\"{}\"}}",
                    json_escape(input),
                    bytes.len(),
                    json_escape(&format!("{:?}", err))
                );
                return Err(CliFailure::gate_silent());
            }
            return Err(CliFailure::gate(format!(
                "engine load failed for '{}': {:?}",
                input, err
            )));
        }
    };
    eng.recalculate_all();

    let mut total_cells = 0usize;
    let mut total_formulas = 0usize;
    let mut total_diags = 0usize;
    let mut formula_errors = 0usize;

    for si in 0..eng.sheet_count() {
        let sid = SheetId(si as u16);
        if let Some(sh) = eng.sheet_ref(sid) {
            total_cells += sh.populated_count();
            if let Some(ext) = sh.extent() {
                for (addr, cell) in
                    sh.iter_populated_in_rect(ext.min_row, ext.min_col, ext.max_row, ext.max_col)
                {
                    if cell.raw_formula.is_some() {
                        total_formulas += 1;
                        if matches!(
                            eng.get(sid, addr).unwrap_or(CellValue::Blank),
                            CellValue::Error(_)
                        ) {
                            formula_errors += 1;
                        }
                    }
                }
            }
        }
        if let Ok(diags) = eng.diagnose_sheet_formulas(sid) {
            for (_, _, list) in diags {
                total_diags += list.len();
            }
        }
    }

    let chart_count = eng.preserved_ooxml_charts().len().max(eng.charts().len());
    let valid = total_diags == 0 && formula_errors == 0 && eng.sheet_count() > 0;

    if json_mode {
        println!(
            "{{\"valid\":{},\"file\":\"{}\",\"bytes\":{},\"sheets\":{},\"cells\":{},\"formulas\":{},\"diagnostics\":{},\"formula_errors\":{},\"charts\":{}}}",
            valid,
            json_escape(input),
            bytes.len(),
            eng.sheet_count(),
            total_cells,
            total_formulas,
            total_diags,
            formula_errors,
            chart_count
        );
        if !valid {
            return Err(CliFailure::gate_silent());
        }
        return Ok(());
    }

    println!(
        "Validation {}: '{}' ({} bytes) | sheets={} cells={} formulas={} diagnostics={} formula_errors={} charts={}",
        if valid { "PASS" } else { "FAIL" },
        input,
        bytes.len(),
        eng.sheet_count(),
        total_cells,
        total_formulas,
        total_diags,
        formula_errors,
        chart_count
    );
    if !valid {
        return Err(CliFailure::gate_silent());
    }
    Ok(())
}

fn cmd_eval(args: &[String]) -> Result<(), CliFailure> {
    let input = args.first().ok_or("eval requires <input.xlsx>")?;
    let mut cell_query: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut edits: Vec<String> = Vec::new();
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
            "--set" if i + 1 < args.len() => {
                edits.push(args[i + 1].clone());
                i += 2;
            }
            other => return Err(CliFailure::runtime(format!("unknown flag '{}'", other))),
        }
    }

    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let t0 = Instant::now();
    let mut eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;
    for spec in &edits {
        let (target, raw_val) = spec
            .split_once('=')
            .ok_or_else(|| format!("--set expects [Sheet!]A1=VALUE, got '{}'", spec))?;
        let (sheet_name, addr_str) = match target.split_once('!') {
            Some((s, a)) => (s.trim_matches('\'').to_owned(), a.trim()),
            None => (
                eng.sheet_names()
                    .first()
                    .copied()
                    .ok_or("workbook has no sheets")?
                    .to_owned(),
                target.trim(),
            ),
        };
        if raw_val.starts_with('=') {
            eng.set(sheet_name.as_str(), addr_str, xlsx6::Formula(raw_val))
                .map_err(|e| format!("set formula {}!{}: {}", sheet_name, addr_str, e))?;
        } else if raw_val.eq_ignore_ascii_case("true") {
            eng.set(sheet_name.as_str(), addr_str, true)
                .map_err(|e| format!("set bool {}!{}: {}", sheet_name, addr_str, e))?;
        } else if raw_val.eq_ignore_ascii_case("false") {
            eng.set(sheet_name.as_str(), addr_str, false)
                .map_err(|e| format!("set bool {}!{}: {}", sheet_name, addr_str, e))?;
        } else if let Ok(num) = raw_val.parse::<f64>() {
            if num.is_finite() {
                eng.set(sheet_name.as_str(), addr_str, num)
                    .map_err(|e| format!("set number {}!{}: {}", sheet_name, addr_str, e))?;
            } else {
                eng.set(sheet_name.as_str(), addr_str, raw_val)
                    .map_err(|e| format!("set text {}!{}: {}", sheet_name, addr_str, e))?;
            }
        } else {
            eng.set(sheet_name.as_str(), addr_str, raw_val)
                .map_err(|e| format!("set text {}!{}: {}", sheet_name, addr_str, e))?;
        }
    }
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

fn cmd_inspect(args: &[String]) -> Result<(), CliFailure> {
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

fn cmd_render(args: &[String]) -> Result<(), CliFailure> {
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
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown render flag '{}'",
                    other
                )))
            }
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

fn cmd_export_svg(args: &[String]) -> Result<(), CliFailure> {
    let input = args.first().ok_or("export-svg requires <input.xlsx>")?;
    let mut out_dir: Option<String> = None;
    let mut out_file: Option<String> = None;
    let mut sheet_filter: Option<String> = None;
    let mut opts = RenderPageOptions::new().with_dpi(96.0);

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" if i + 1 < args.len() => {
                out_dir = Some(args[i + 1].clone());
                i += 2;
            }
            "-o" | "--out" if i + 1 < args.len() => {
                out_file = Some(args[i + 1].clone());
                i += 2;
            }
            "--sheet" if i + 1 < args.len() => {
                sheet_filter = Some(args[i + 1].clone());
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
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown export-svg flag '{}'",
                    other
                )))
            }
        }
    }
    if out_dir.is_none() && out_file.is_none() {
        return Err(CliFailure::runtime(
            "export-svg requires --out-dir <dir> or -o <out.svg>",
        ));
    }

    let bytes = fs::read(input).map_err(|e| format!("read '{}': {}", input, e))?;
    let mut eng = WorkbookEngine::from_xlsx_bytes(&bytes)
        .map_err(|e| format!("decode '{}': {:?}", input, e))?;
    eng.recalculate_all();
    let fonts = FontRegistry::load_system_defaults();

    let all_svgs: Vec<(String, String)> = if let Some(ref name) = sheet_filter {
        xlsx6::render_sheet_pages_to_svg(&mut eng, name.as_str(), &fonts, &opts)
            .map_err(|e| format!("export-svg sheet '{}': {}", name, e))?
            .into_iter()
            .map(|(_, svg)| (name.clone(), svg))
            .collect()
    } else {
        xlsx6::render_workbook_pages_to_svg(&mut eng, &fonts, &opts)
            .map_err(|e| format!("export-svg workbook: {}", e))?
            .into_iter()
            .map(|(sname, _, svg)| (sname, svg))
            .collect()
    };

    if let Some(ref single) = out_file {
        let (_, svg) = all_svgs
            .first()
            .ok_or("export-svg produced 0 pages for workbook")?;
        if let Some(parent) = Path::new(single).parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("mkdir '{}': {}", parent.display(), e))?;
            }
        }
        fs::write(single, svg).map_err(|e| format!("write '{}': {}", single, e))?;
        println!("Exported SVG ({} bytes) -> {}", svg.len(), single);
    }

    if let Some(ref dir) = out_dir {
        fs::create_dir_all(dir).map_err(|e| format!("mkdir '{}': {}", dir, e))?;
        for (idx, (sname, svg)) in all_svgs.iter().enumerate() {
            let p = PathBuf::from(dir).join(format!("page_{:03}.svg", idx + 1));
            fs::write(&p, svg).map_err(|e| format!("write '{}': {}", p.display(), e))?;
            println!(
                "Exported SVG page {} ({} bytes, sheet='{}') -> {}",
                idx + 1,
                svg.len(),
                sname,
                p.display()
            );
        }
    }
    println!("Total exported SVG pages: {}", all_svgs.len());
    Ok(())
}

fn pad_rgba_to_canvas(w: u32, h: u32, rgba: &[u8], tw: u32, th: u32) -> Vec<u8> {
    if w == tw && h == th {
        return rgba.to_vec();
    }
    let mut out = vec![255u8; (tw as usize) * (th as usize) * 4];
    let cw = w.min(tw) as usize;
    let ch = h.min(th) as usize;
    let src_stride = (w as usize) * 4;
    let dst_stride = (tw as usize) * 4;
    let copy_len = cw * 4;
    for y in 0..ch {
        out[y * dst_stride..y * dst_stride + copy_len]
            .copy_from_slice(&rgba[y * src_stride..y * src_stride + copy_len]);
    }
    out
}

fn compute_ssim_8x8(w: usize, h: usize, a: &[u8], b: &[u8]) -> f64 {
    let c1 = 6.5025_f64;
    let c2 = 58.5225_f64;
    let block = 8usize;
    if w < block || h < block {
        let total = w.saturating_mul(h).max(1);
        let mut s1 = 0.0;
        let mut s2 = 0.0;
        let mut s11 = 0.0;
        let mut s22 = 0.0;
        let mut s12 = 0.0;
        for px in 0..total {
            let i = px * 4;
            let y1 = 0.299 * (a[i] as f64) + 0.587 * (a[i + 1] as f64) + 0.114 * (a[i + 2] as f64);
            let y2 = 0.299 * (b[i] as f64) + 0.587 * (b[i + 1] as f64) + 0.114 * (b[i + 2] as f64);
            s1 += y1;
            s2 += y2;
            s11 += y1 * y1;
            s22 += y2 * y2;
            s12 += y1 * y2;
        }
        let nf = total as f64;
        let mu1 = s1 / nf;
        let mu2 = s2 / nf;
        let v1 = (s11 / nf - mu1 * mu1).max(0.0);
        let v2 = (s22 / nf - mu2 * mu2).max(0.0);
        let cov = s12 / nf - mu1 * mu2;
        return ((2.0 * mu1 * mu2 + c1) * (2.0 * cov + c2))
            / ((mu1 * mu1 + mu2 * mu2 + c1) * (v1 + v2 + c2));
    }
    let stride = w * 4;
    let mut ssim_sum = 0.0;
    let mut blocks = 0usize;
    let mut by = 0usize;
    while by + block <= h {
        let mut bx = 0usize;
        while bx + block <= w {
            let mut s1 = 0.0;
            let mut s2 = 0.0;
            let mut s11 = 0.0;
            let mut s22 = 0.0;
            let mut s12 = 0.0;
            let mut n = 0usize;
            for dy in (0..block).step_by(2) {
                let row = (by + dy) * stride;
                for dx in (0..block).step_by(2) {
                    let i = row + (bx + dx) * 4;
                    let y1 = 0.299 * (a[i] as f64)
                        + 0.587 * (a[i + 1] as f64)
                        + 0.114 * (a[i + 2] as f64);
                    let y2 = 0.299 * (b[i] as f64)
                        + 0.587 * (b[i + 1] as f64)
                        + 0.114 * (b[i + 2] as f64);
                    s1 += y1;
                    s2 += y2;
                    s11 += y1 * y1;
                    s22 += y2 * y2;
                    s12 += y1 * y2;
                    n += 1;
                }
            }
            let nf = n as f64;
            let mu1 = s1 / nf;
            let mu2 = s2 / nf;
            let v1 = (s11 / nf - mu1 * mu1).max(0.0);
            let v2 = (s22 / nf - mu2 * mu2).max(0.0);
            let cov = s12 / nf - mu1 * mu2;
            ssim_sum += ((2.0 * mu1 * mu2 + c1) * (2.0 * cov + c2))
                / ((mu1 * mu1 + mu2 * mu2 + c1) * (v1 + v2 + c2));
            blocks += 1;
            bx += block;
        }
        by += block;
    }
    if blocks == 0 {
        1.0
    } else {
        ssim_sum / (blocks as f64)
    }
}

fn cmd_render_diff(args: &[String]) -> Result<(), CliFailure> {
    if args.len() < 2 {
        return Err(CliFailure::runtime(
            "render-diff requires <a.png> <b.png> [--threshold <pct>] [--diff-out <out.png>]",
        ));
    }
    let path_a = &args[0];
    let path_b = &args[1];
    let mut threshold: Option<f64> = None;
    let mut diff_out: Option<String> = None;

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--threshold" if i + 1 < args.len() => {
                threshold = Some(
                    args[i + 1]
                        .parse::<f64>()
                        .map_err(|_| format!("invalid --threshold '{}'", args[i + 1]))?,
                );
                i += 2;
            }
            "--diff-out" if i + 1 < args.len() => {
                diff_out = Some(args[i + 1].clone());
                i += 2;
            }
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown render-diff flag '{}'",
                    other
                )))
            }
        }
    }

    let bytes_a = fs::read(path_a).map_err(|e| format!("read '{}': {}", path_a, e))?;
    let bytes_b = fs::read(path_b).map_err(|e| format!("read '{}': {}", path_b, e))?;
    let (wa, ha, rgba_a_raw) =
        decode_png_to_rgba(&bytes_a).map_err(|e| format!("decode '{}': {}", path_a, e))?;
    let (wb, hb, rgba_b_raw) =
        decode_png_to_rgba(&bytes_b).map_err(|e| format!("decode '{}': {}", path_b, e))?;

    let dims_match = wa == wb && ha == hb;
    let tw = wa.max(wb);
    let th = ha.max(hb);
    let a = pad_rgba_to_canvas(wa, ha, &rgba_a_raw, tw, th);
    let b = pad_rgba_to_canvas(wb, hb, &rgba_b_raw, tw, th);

    let total_pixels = (tw as usize).saturating_mul(th as usize);
    let mut mismatched_pixels = 0usize;
    let mut abs_sum = 0u64;
    let mut sq_sum = 0u64;
    let mut diff_rgba = if diff_out.is_some() {
        vec![0u8; total_pixels * 4]
    } else {
        Vec::new()
    };

    for px in 0..total_pixels {
        let off = px * 4;
        let dr = a[off].abs_diff(b[off]) as u64;
        let dg = a[off + 1].abs_diff(b[off + 1]) as u64;
        let db = a[off + 2].abs_diff(b[off + 2]) as u64;
        let da = a[off + 3].abs_diff(b[off + 3]) as u64;
        let max_d = dr.max(dg).max(db).max(da);
        if max_d > 0 {
            mismatched_pixels += 1;
        }
        abs_sum += dr + dg + db;
        sq_sum += dr * dr + dg * dg + db * db;

        if !diff_rgba.is_empty() {
            if max_d == 0 {
                // Dimmed grayscale context for unchanged pixels
                let lum = ((a[off] as u32 * 77 + a[off + 1] as u32 * 150 + a[off + 2] as u32 * 29)
                    >> 8) as u8;
                let dimmed = 220u8.saturating_add(lum / 8);
                diff_rgba[off] = dimmed;
                diff_rgba[off + 1] = dimmed;
                diff_rgba[off + 2] = dimmed;
                diff_rgba[off + 3] = 255;
            } else {
                let amp = (max_d.saturating_mul(6)).min(255) as u8;
                diff_rgba[off] = 255;
                diff_rgba[off + 1] = 255u8.saturating_sub(amp);
                diff_rgba[off + 2] = 64u8.saturating_sub(amp / 4);
                diff_rgba[off + 3] = 255;
            }
        }
    }

    if let Some(ref out_p) = diff_out {
        if let Some(parent) = Path::new(out_p).parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("mkdir '{}': {}", parent.display(), e))?;
            }
        }
        let png = encode_rgba_to_png(tw, th, &diff_rgba);
        fs::write(out_p, png).map_err(|e| format!("write '{}': {}", out_p, e))?;
    }

    let denom_px = total_pixels.max(1) as f64;
    let denom_ch = (total_pixels.max(1) as f64) * 3.0;
    let mismatch_percent = 100.0 * (mismatched_pixels as f64) / denom_px;
    let mae = (abs_sum as f64) / denom_ch;
    let rmse = ((sq_sum as f64) / denom_ch).sqrt();
    let psnr = if rmse == 0.0 {
        99.99
    } else {
        20.0 * (255.0 / rmse).log10()
    };
    let ssim_approx = compute_ssim_8x8(tw as usize, th as usize, &a, &b);

    let passed = match threshold {
        Some(limit) => dims_match && mismatch_percent <= limit,
        None => true,
    };

    println!(
        "{{\"width\":{},\"height\":{},\"dimensions_match\":{},\"total_pixels\":{},\"mismatched_pixels\":{},\"mismatch_percent\":{:.4},\"mae\":{:.4},\"rmse\":{:.4},\"psnr\":{:.4},\"ssim_approx\":{:.6},\"passed\":{}}}",
        tw,
        th,
        dims_match,
        total_pixels,
        mismatched_pixels,
        mismatch_percent,
        mae,
        rmse,
        psnr,
        ssim_approx,
        passed
    );

    if !passed {
        return Err(CliFailure::gate_silent());
    }
    Ok(())
}

fn cmd_pdf(args: &[String]) -> Result<(), CliFailure> {
    let input = args.first().ok_or("pdf requires <input.xlsx>")?;
    let mut out_file: Option<String> = None;
    let mut sheet_filter: Option<String> = None;
    let mut font_path: Option<String> = None;
    let mut strict_font_path: Option<String> = None;
    let mut opts = PdfExportOptions::default();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" if i + 1 < args.len() => {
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
            other => return Err(CliFailure::runtime(format!("unknown pdf flag '{}'", other))),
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

fn cmd_diff_calc(args: &[String]) -> Result<(), CliFailure> {
    if args.len() < 2 {
        return Err(CliFailure::runtime("diff-calc requires <a.xlsx> <b.xlsx>"));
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

fn cmd_explain_plan(args: &[String]) -> Result<(), CliFailure> {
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
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown explain-plan flag '{}'",
                    other
                )))
            }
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

fn cmd_verify_corpus(args: &[String]) -> Result<(), CliFailure> {
    let mut manifest = PathBuf::from("tests/fixtures/external/MANIFEST.sha256.tsv");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--manifest" && i + 1 < args.len() {
            manifest = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            return Err(CliFailure::runtime(format!(
                "unknown verify-corpus flag '{}'",
                args[i]
            )));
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

fn cmd_bench(args: &[String]) -> Result<(), CliFailure> {
    let mut rows = 5_000usize;
    let mut warmup_iters = 1usize;
    let mut measured_iters = 5usize;
    let mut json_mode = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--rows" if i + 1 < args.len() => {
                rows = args[i + 1]
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --rows '{}'", args[i + 1]))?;
                i += 2;
            }
            "--warmup" if i + 1 < args.len() => {
                warmup_iters = args[i + 1]
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --warmup '{}'", args[i + 1]))?;
                i += 2;
            }
            "--iters" if i + 1 < args.len() => {
                measured_iters = args[i + 1]
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --iters '{}'", args[i + 1]))?
                    .max(1);
                i += 2;
            }
            "--json" => {
                json_mode = true;
                i += 1;
            }
            other => {
                return Err(CliFailure::runtime(format!(
                    "unknown bench flag '{}'",
                    other
                )))
            }
        }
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
        let target = ((q as usize * 37) % rows.max(1)) + 1;
        let f = format!("=XLOOKUP({}, $A$1:$A${}, $B$1:$B${})", target, rows, rows);
        eng.set("Bench", (q, 3), f.as_str())
            .map_err(|e| e.to_string())?;
    }
    for q in 1..=20u32 {
        eng.set("Bench", (q, 4), "=SUM(A:A)")
            .map_err(|e| e.to_string())?;
    }

    // Warm-up passes to stabilize CPU frequency, allocator caches, and instruction cache
    let mut encoded = Vec::new();
    for _ in 0..warmup_iters {
        eng.recalculate_all();
        encoded = eng.to_xlsx_bytes();
        let _ = WorkbookEngine::from_xlsx_bytes(&encoded).map_err(|e| format!("{:?}", e))?;
    }

    let mut recalc_samples = Vec::with_capacity(measured_iters);
    let mut encode_samples = Vec::with_capacity(measured_iters);
    let mut decode_samples = Vec::with_capacity(measured_iters);
    for _ in 0..measured_iters {
        let t0 = Instant::now();
        eng.recalculate_all();
        recalc_samples.push(t0.elapsed().as_micros());

        let t_enc = Instant::now();
        encoded = eng.to_xlsx_bytes();
        encode_samples.push(t_enc.elapsed().as_micros());

        let t_dec = Instant::now();
        let _decoded = WorkbookEngine::from_xlsx_bytes(&encoded).map_err(|e| format!("{:?}", e))?;
        decode_samples.push(t_dec.elapsed().as_micros());
    }
    recalc_samples.sort_unstable();
    encode_samples.sort_unstable();
    decode_samples.sort_unstable();
    let mid = measured_iters / 2;
    let elapsed_us = recalc_samples[mid];
    let encode_us = encode_samples[mid];
    let decode_us = decode_samples[mid];

    let stats = eng.last_query_stats();
    let plan = eng.explain_calc_plan();
    let diags = diagnose_formula_rich("=XLOKUP(A1, A:A, B:B)");

    if json_mode {
        println!(
            "{{\"rows\":{},\"warmup_iters\":{},\"measured_iters\":{},\"recalc_us\":{},\"xlsx_encode_us\":{},\"xlsx_decode_us\":{},\"xlsx_bytes\":{},\"formulas_evaluated\":{},\"cse_hits\":{},\"zone_stripes_fast\":{},\"hash_index_builds\":{},\"hash_index_probes\":{},\"estimated_speedup\":{:.2},\"diag_suggestions\":{}}}",
            rows,
            warmup_iters,
            measured_iters,
            elapsed_us,
            encode_us,
            decode_us,
            encoded.len(),
            stats.formulas_evaluated,
            stats.cse_hits,
            stats.zone_stripes_fast,
            stats.hash_index_builds,
            stats.hash_index_probes,
            plan.estimated_speedup(),
            diags.len()
        );
    } else {
        println!(
            "Bench (rows={}, warmup={}, median-of-{}): recalc={} us | encode={} us | decode={} us | formulas={} cse_hits={} zone_fast={} rh_builds={} rh_probes={} | est_speedup={:.1}x | diag_suggestions={}",
            rows,
            warmup_iters,
            measured_iters,
            elapsed_us,
            encode_us,
            decode_us,
            stats.formulas_evaluated,
            stats.cse_hits,
            stats.zone_stripes_fast,
            stats.hash_index_builds,
            stats.hash_index_probes,
            plan.estimated_speedup(),
            diags.len()
        );
    }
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
        "init-sample" => cmd_init_sample(&args[2..]),
        "validate" => cmd_validate(&args[2..]),
        "eval" => cmd_eval(&args[2..]),
        "inspect" => cmd_inspect(&args[2..]),
        "render" => cmd_render(&args[2..]),
        "export-svg" => cmd_export_svg(&args[2..]),
        "render-diff" => cmd_render_diff(&args[2..]),
        "pdf" => cmd_pdf(&args[2..]),
        "diff-calc" => cmd_diff_calc(&args[2..]),
        "verify-corpus" => cmd_verify_corpus(&args[2..]),
        "explain-plan" => cmd_explain_plan(&args[2..]),
        "bench" => cmd_bench(&args[2..]),
        other => Err(CliFailure::runtime(format!(
            "unknown subcommand '{}' (run `xlsx6 --help`)",
            other
        ))),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(fail) => {
            if let Some(msg) = fail.message {
                eprintln!("error: {}", msg);
            }
            ExitCode::from(fail.code)
        }
    }
}
