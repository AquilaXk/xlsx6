#![forbid(unsafe_code)]

//! Direct end-to-end integration tests for the `xlsx6` CLI binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use xlsx6::{
    decode_png_to_rgba, decode_xlsx, sha256_digest, CellAddr, CellValue, Formula, Style,
    WorkbookBuilder, WorkbookEngine,
};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_xlsx6")
}

fn make_temp_dir(label: &str) -> PathBuf {
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "xlsx6_cli_it_{}_{}_{}_{}",
        label,
        std::process::id(),
        nanos,
        seq
    ));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        Self(make_temp_dir(label))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(cli_bin())
        .args(args)
        .output()
        .expect("spawn xlsx6 CLI binary")
}

fn build_sample_workbook_bytes() -> Vec<u8> {
    let header_style = Style::new().bold();
    let mut wb = WorkbookBuilder::new("Summary")
        .header_row(
            "A1",
            &["Item", "Qty", "Price", "Total"],
            Some(&header_style),
        )
        .expect("header_row")
        .cell("A2", "Alpha")
        .expect("A2")
        .cell("B2", 4.0)
        .expect("B2")
        .cell("C2", 12.5)
        .expect("C2")
        .cell("D2", Formula("=B2*C2"))
        .expect("D2")
        .cell("A3", "Beta")
        .expect("A3")
        .cell("B3", 6.0)
        .expect("B3")
        .cell("C3", 10.0)
        .expect("C3")
        .cell("D3", Formula("=B3*C3"))
        .expect("D3")
        .cell("A4", "Grand Total")
        .expect("A4")
        .cell("D4", Formula("=SUM(D2:D3)"))
        .expect("D4")
        .build();
    wb.add_sheet("Notes");
    wb.set("Notes", "A1", "Quarter Summary").expect("Notes!A1");
    wb.set("Notes", "B1", Formula("=Summary!D4*2"))
        .expect("Notes!B1");
    wb.recalculate_all();
    wb.to_xlsx_bytes()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let d = sha256_digest(bytes);
    let mut s = String::with_capacity(64);
    for b in d {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

#[test]
fn cli_help_and_no_args_exit_zero() {
    for args in [&[][..], &["--help"], &["-h"], &["help"]] {
        let out = run_cli(args);
        assert!(
            out.status.success(),
            "args {:?} should succeed, stderr={}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("USAGE:"));
        assert!(stdout.contains("xlsx6 init-sample"));
        assert!(stdout.contains("xlsx6 validate"));
        assert!(stdout.contains("xlsx6 eval"));
        assert!(stdout.contains("xlsx6 inspect"));
        assert!(stdout.contains("xlsx6 render"));
        assert!(stdout.contains("xlsx6 export-svg"));
        assert!(stdout.contains("xlsx6 render-diff"));
        assert!(stdout.contains("xlsx6 pdf"));
        assert!(stdout.contains("xlsx6 explain-plan"));
        assert!(stdout.contains("xlsx6 verify-corpus"));
        assert!(stdout.contains("xlsx6 bench"));
    }
}

#[test]
fn cli_unknown_subcommand_exits_nonzero() {
    let out = run_cli(&["does-not-exist"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unknown subcommand"));
}

#[test]
fn cli_eval_summary_and_cell_query() {
    let tmp = TempDirGuard::new("eval");
    let wb_path = tmp.path().join("sample.xlsx");
    fs::write(&wb_path, build_sample_workbook_bytes()).expect("write sample.xlsx");
    let wb_str = wb_path.to_str().expect("utf8 path");

    // 1. Summary recalculation output
    let summary = run_cli(&["eval", wb_str]);
    assert!(
        summary.status.success(),
        "eval summary failed: {}",
        String::from_utf8_lossy(&summary.stderr)
    );
    let stdout = String::from_utf8_lossy(&summary.stdout);
    assert!(stdout.contains("Recalculated"));
    assert!(stdout.contains("2 sheets"));

    // 2. Explicit sheet!cell query
    let q1 = run_cli(&["eval", wb_str, "--cell", "Summary!D4"]);
    assert!(q1.status.success());
    assert_eq!(
        String::from_utf8_lossy(&q1.stdout).trim(),
        "Summary!D4 = 110"
    );

    // 3. Cross-sheet formula query
    let q2 = run_cli(&["eval", wb_str, "--cell", "Notes!B1"]);
    assert!(q2.status.success());
    assert_eq!(String::from_utf8_lossy(&q2.stdout).trim(), "Notes!B1 = 220");

    // 4. Default first-sheet cell query (without sheet prefix)
    let q3 = run_cli(&["eval", wb_str, "--cell", "D2"]);
    assert!(q3.status.success());
    assert_eq!(
        String::from_utf8_lossy(&q3.stdout).trim(),
        "Summary!D2 = 50"
    );
}

#[test]
fn cli_eval_writes_recalculated_out_file() {
    let tmp = TempDirGuard::new("eval_out");
    let in_path = tmp.path().join("in.xlsx");
    let out_path = tmp.path().join("out.xlsx");
    fs::write(&in_path, build_sample_workbook_bytes()).expect("write in.xlsx");

    let out = run_cli(&[
        "eval",
        in_path.to_str().expect("in utf8"),
        "--out",
        out_path.to_str().expect("out utf8"),
    ]);
    assert!(
        out.status.success(),
        "eval --out failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out_path.is_file());

    let out_bytes = fs::read(&out_path).expect("read out.xlsx");
    let pkg = decode_xlsx(&out_bytes).expect("decode recalculated out.xlsx");
    assert_eq!(pkg.sheets.len(), 2);
    assert_eq!(
        pkg.sheets[0].get_value(CellAddr::from_a1("D4").expect("D4")),
        CellValue::Number(110.0)
    );
    assert_eq!(
        pkg.sheets[1].get_value(CellAddr::from_a1("B1").expect("B1")),
        CellValue::Number(220.0)
    );
}

#[test]
fn cli_inspect_reports_sheets_cells_and_extent() {
    let tmp = TempDirGuard::new("inspect");
    let wb_path = tmp.path().join("inspect.xlsx");
    fs::write(&wb_path, build_sample_workbook_bytes()).expect("write inspect.xlsx");

    let out = run_cli(&["inspect", wb_path.to_str().expect("utf8 path")]);
    assert!(
        out.status.success(),
        "inspect failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Sheets (2):"));
    assert!(stdout.contains("[0] 'Summary'"));
    assert!(stdout.contains("[1] 'Notes'"));
    assert!(stdout.contains("extent=A1:D4"));
    assert!(stdout.contains("Embedded OOXML charts:"));
}

#[test]
fn cli_render_writes_valid_decodable_png_pages() {
    let tmp = TempDirGuard::new("render");
    let wb_path = tmp.path().join("render.xlsx");
    let png_dir = tmp.path().join("png_out");
    fs::write(&wb_path, build_sample_workbook_bytes()).expect("write render.xlsx");

    let out = run_cli(&[
        "render",
        wb_path.to_str().expect("wb utf8"),
        "--out-dir",
        png_dir.to_str().expect("dir utf8"),
        "--dpi",
        "96",
        "--gridlines",
        "--no-hf",
    ]);
    assert!(
        out.status.success(),
        "render failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Total rendered pages: 2"));

    let p1 = png_dir.join("page_001.png");
    let p2 = png_dir.join("page_002.png");
    assert!(p1.is_file());
    assert!(p2.is_file());

    let png_bytes = fs::read(&p1).expect("read page_001.png");
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");
    let (w, h, rgba) = decode_png_to_rgba(&png_bytes).expect("decode rendered PNG");
    assert!(w >= 400 && h >= 400);
    assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
}

#[test]
fn cli_render_sheet_filter_and_strict_font_fail_closed() {
    let tmp = TempDirGuard::new("render_sheet");
    let wb_path = tmp.path().join("render_sheet.xlsx");
    let png_dir = tmp.path().join("sheet_only");
    fs::write(&wb_path, build_sample_workbook_bytes()).expect("write workbook");

    let ok = run_cli(&[
        "render",
        wb_path.to_str().expect("wb utf8"),
        "--out-dir",
        png_dir.to_str().expect("dir utf8"),
        "--sheet",
        "Notes",
        "--dpi",
        "72",
    ]);
    assert!(
        ok.status.success(),
        "render --sheet failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(String::from_utf8_lossy(&ok.stdout).contains("Total rendered pages: 1"));
    assert!(png_dir.join("page_001.png").is_file());
    assert!(!png_dir.join("page_002.png").exists());

    // Fail-closed strict-font with missing font file
    let bad = run_cli(&[
        "render",
        wb_path.to_str().expect("wb utf8"),
        "--out-dir",
        png_dir.to_str().expect("dir utf8"),
        "--strict-font",
        "/nonexistent/missing_font.ttf",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("failed to load --strict-font"));
}

#[test]
fn cli_pdf_exports_valid_pdf_1_7_document() {
    let tmp = TempDirGuard::new("pdf");
    let wb_path = tmp.path().join("pdf.xlsx");
    let pdf_path = tmp.path().join("out.pdf");
    fs::write(&wb_path, build_sample_workbook_bytes()).expect("write workbook");

    let out = run_cli(&[
        "pdf",
        wb_path.to_str().expect("wb utf8"),
        "--out",
        pdf_path.to_str().expect("pdf utf8"),
        "--sheet",
        "Summary",
        "--gridlines",
        "--no-hf",
    ]);
    assert!(
        out.status.success(),
        "pdf failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Exported PDF 1.7"));

    let pdf_bytes = fs::read(&pdf_path).expect("read out.pdf");
    assert!(pdf_bytes.starts_with(b"%PDF-1.7"));
    let tail = String::from_utf8_lossy(&pdf_bytes[pdf_bytes.len().saturating_sub(64)..]);
    assert!(tail.contains("%%EOF"), "PDF missing %%EOF trailer");
}

#[test]
fn cli_diff_calc_detects_identical_and_divergent_workbooks() {
    let tmp = TempDirGuard::new("diff");
    let a_path = tmp.path().join("a.xlsx");
    let b_path = tmp.path().join("b.xlsx");

    let bytes_a = build_sample_workbook_bytes();
    fs::write(&a_path, &bytes_a).expect("write a.xlsx");

    let mut wb_b = WorkbookEngine::from_xlsx_bytes(&bytes_a).expect("load a.xlsx");
    wb_b.set("Summary", "B2", 99.0).expect("mutate B2");
    wb_b.recalculate_all();
    fs::write(&b_path, wb_b.to_xlsx_bytes()).expect("write b.xlsx");

    let same = run_cli(&[
        "diff-calc",
        a_path.to_str().expect("a utf8"),
        a_path.to_str().expect("a utf8"),
    ]);
    assert!(same.status.success());
    let same_out = String::from_utf8_lossy(&same.stdout);
    assert!(same_out.contains("0 mismatch(es) | exact_match=true"));

    let diff = run_cli(&[
        "diff-calc",
        a_path.to_str().expect("a utf8"),
        b_path.to_str().expect("b utf8"),
    ]);
    assert!(diff.status.success());
    let diff_out = String::from_utf8_lossy(&diff.stdout);
    assert!(diff_out.contains("exact_match=false"));
}

#[test]
fn cli_explain_plan_text_and_json_modes() {
    let tmp = TempDirGuard::new("explain");
    let wb_path = tmp.path().join("plan.xlsx");
    fs::write(&wb_path, build_sample_workbook_bytes()).expect("write plan.xlsx");
    let wb_str = wb_path.to_str().expect("wb utf8");

    let txt = run_cli(&["explain-plan", wb_str, "--mem-budget-kb", "16384"]);
    assert!(
        txt.status.success(),
        "explain-plan text failed: {}",
        String::from_utf8_lossy(&txt.stderr)
    );
    assert!(!String::from_utf8_lossy(&txt.stdout).trim().is_empty());

    let json = run_cli(&["explain-plan", wb_str, "--json"]);
    assert!(
        json.status.success(),
        "explain-plan json failed: {}",
        String::from_utf8_lossy(&json.stderr)
    );
    let jtxt = String::from_utf8_lossy(&json.stdout);
    let trimmed = jtxt.trim();
    assert!(trimmed.starts_with('{') && trimmed.ends_with('}'));
}

#[test]
fn cli_verify_corpus_with_isolated_manifest_and_missing_manifest_error() {
    let tmp = TempDirGuard::new("corpus");
    let fixture_bytes = build_sample_workbook_bytes();
    let rel_name = "sample_fixture.xlsx";
    fs::write(tmp.path().join(rel_name), &fixture_bytes).expect("write fixture");

    let manifest_path = tmp.path().join("MANIFEST.sha256.tsv");
    let manifest_content = format!(
        "rel_path\tsize_bytes\tsha256\tsource_repo\tlicense\tupstream_path\n{}\t{}\t{}\thttps://example.invalid/corpus\tMIT\t{}\n",
        rel_name,
        fixture_bytes.len(),
        sha256_hex(&fixture_bytes),
        rel_name
    );
    fs::write(&manifest_path, manifest_content).expect("write manifest");

    let ok = run_cli(&[
        "verify-corpus",
        "--manifest",
        manifest_path.to_str().expect("manifest utf8"),
    ]);
    assert!(
        ok.status.success(),
        "verify-corpus failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(stdout.contains("Corpus verified: total=1 (.xlsx/.xlsm=1"));
    assert!(stdout.contains("(100.00%) | #NAME?=0"));

    // Missing manifest must exit non-zero
    let missing = run_cli(&["verify-corpus", "--manifest", "/nonexistent/MANIFEST.tsv"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("read manifest"));
}

#[test]
fn cli_bench_and_error_exit_codes() {
    let ok = run_cli(&["bench", "--rows", "200"]);
    assert!(
        ok.status.success(),
        "bench failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(stdout.contains("Bench (rows=200, warmup=1, median-of-5): recalc="));
    assert!(stdout.contains("est_speedup="));

    // Error exit codes across subcommands for invalid arguments & missing files
    let error_cases: &[&[&str]] = &[
        &["eval"],
        &["eval", "/nonexistent/missing.xlsx"],
        &["eval", "foo.xlsx", "--bogus-flag"],
        &["inspect"],
        &["inspect", "/nonexistent/missing.xlsx"],
        &["render"],
        &["render", "foo.xlsx"],
        &[
            "render",
            "foo.xlsx",
            "--dpi",
            "not-a-number",
            "--out-dir",
            ".",
        ],
        &["pdf"],
        &["pdf", "foo.xlsx"],
        &["pdf", "foo.xlsx", "--bogus"],
        &["diff-calc", "only_one.xlsx"],
        &["explain-plan"],
        &["explain-plan", "foo.xlsx", "--mem-budget-kb", "nope"],
        &["verify-corpus", "--bogus"],
        &["bench", "--rows", "not-an-int"],
    ];

    for case in error_cases {
        let res = run_cli(case);
        assert!(
            !res.status.success(),
            "expected non-zero exit for {:?}",
            case
        );
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            stderr.contains("error:"),
            "expected 'error:' on stderr for {:?}, got {:?}",
            case,
            stderr
        );
    }
}

#[test]
fn cli_init_sample_validate_export_svg_render_diff_and_bench_json() {
    let tmp = TempDirGuard::new("parity_cmds");
    let sample_path = tmp.path().join("sample.xlsx");
    let sample_str = sample_path.to_str().expect("sample utf8");

    // 1. init-sample
    let init = run_cli(&["init-sample", "-o", sample_str]);
    assert!(
        init.status.success(),
        "init-sample failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    assert!(sample_path.is_file());
    let init_out = String::from_utf8_lossy(&init.stdout);
    assert!(init_out.contains("2 sheets"));
    assert!(init_out.contains("1 chart(s)"));

    let sample_bytes = fs::read(&sample_path).expect("read sample");
    let mut eng = WorkbookEngine::from_xlsx_bytes(&sample_bytes).expect("decode sample");
    eng.recalculate_all();
    assert_eq!(
        eng.get("Q4_Summary", "C6").expect("C6"),
        CellValue::Number(12000.0)
    );
    assert_eq!(
        eng.get("Q4_Summary", "B10").expect("B10"),
        CellValue::Text("APPROVED".to_owned())
    );
    assert_eq!(eng.charts().len(), 1);

    // 2. validate (valid text + JSON, plus invalid corrupt -> exit 2)
    let val_ok = run_cli(&["validate", sample_str]);
    assert!(
        val_ok.status.success(),
        "validate failed: {}",
        String::from_utf8_lossy(&val_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&val_ok.stdout).contains("Validation PASS"));

    let val_json = run_cli(&["validate", sample_str, "--json"]);
    assert!(val_json.status.success());
    let vj = String::from_utf8_lossy(&val_json.stdout);
    assert!(vj.contains("\"valid\":true"));
    assert!(vj.contains("\"charts\":1"));

    let corrupt_path = tmp.path().join("corrupt.xlsx");
    fs::write(&corrupt_path, b"not-a-zip-archive").expect("write corrupt");
    let val_bad = run_cli(&[
        "validate",
        corrupt_path.to_str().expect("corrupt utf8"),
        "--json",
    ]);
    assert_eq!(val_bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&val_bad.stdout).contains("\"valid\":false"));

    // 3. export-svg (--out-dir and -o)
    let svg_dir = tmp.path().join("svg_pages");
    let svg_single = tmp.path().join("first_page.svg");
    let exp_svg = run_cli(&[
        "export-svg",
        sample_str,
        "--out-dir",
        svg_dir.to_str().expect("svg_dir utf8"),
        "-o",
        svg_single.to_str().expect("svg_single utf8"),
        "--gridlines",
    ]);
    assert!(
        exp_svg.status.success(),
        "export-svg failed: {}",
        String::from_utf8_lossy(&exp_svg.stderr)
    );
    let svg_content = fs::read_to_string(&svg_single).expect("read single svg");
    assert!(svg_content.starts_with("<svg "));
    assert!(svg_dir.join("page_001.svg").is_file());

    // 4. render + eval roundtrip + render-diff (0% identical -> exit 0, mutated -> exit 2 + diff PNG)
    let rt_path = tmp.path().join("roundtrip.xlsx");
    let rt = run_cli(&[
        "eval",
        sample_str,
        "--out",
        rt_path.to_str().expect("rt utf8"),
    ]);
    assert!(rt.status.success());

    let png_a = tmp.path().join("png_a");
    let png_b = tmp.path().join("png_b");
    assert!(run_cli(&[
        "render",
        sample_str,
        "--out-dir",
        png_a.to_str().expect("png_a utf8"),
        "--sheet",
        "Q4_Summary",
        "--dpi",
        "96",
    ])
    .status
    .success());
    assert!(run_cli(&[
        "render",
        rt_path.to_str().expect("rt utf8"),
        "--out-dir",
        png_b.to_str().expect("png_b utf8"),
        "--sheet",
        "Q4_Summary",
        "--dpi",
        "96",
    ])
    .status
    .success());

    let p1_a = png_a.join("page_001.png");
    let p1_b = png_b.join("page_001.png");
    let diff_ok = run_cli(&[
        "render-diff",
        p1_a.to_str().expect("p1_a"),
        p1_b.to_str().expect("p1_b"),
        "--threshold",
        "2.0",
    ]);
    assert!(
        diff_ok.status.success(),
        "render-diff identical failed: {}",
        String::from_utf8_lossy(&diff_ok.stderr)
    );
    let diff_ok_json = String::from_utf8_lossy(&diff_ok.stdout);
    assert!(diff_ok_json.contains("\"mismatch_percent\":0.0000"));
    assert!(diff_ok_json.contains("\"ssim_approx\":1.000000"));
    assert!(diff_ok_json.contains("\"passed\":true"));

    // Mutated PNG should exceed tight threshold and exit 2 while writing valid diff PNG
    let p2_other = tmp.path().join("png_other");
    assert!(run_cli(&[
        "render",
        sample_str,
        "--out-dir",
        p2_other.to_str().expect("p2_other utf8"),
        "--sheet",
        "FX_Summary",
        "--dpi",
        "96",
    ])
    .status
    .success());
    let diff_png = tmp.path().join("diff_out.png");
    let diff_fail = run_cli(&[
        "render-diff",
        p1_a.to_str().expect("p1_a"),
        p2_other.join("page_001.png").to_str().expect("other png"),
        "--threshold",
        "0.01",
        "--diff-out",
        diff_png.to_str().expect("diff_png"),
    ]);
    assert_eq!(diff_fail.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&diff_fail.stdout).contains("\"passed\":false"));
    let diff_bytes = fs::read(&diff_png).expect("read diff_out.png");
    assert_eq!(&diff_bytes[..8], b"\x89PNG\r\n\x1a\n");

    // 5. bench --json
    let bench_json = run_cli(&["bench", "--rows", "200", "--json"]);
    assert!(bench_json.status.success());
    let bj = String::from_utf8_lossy(&bench_json.stdout);
    assert!(bj.contains("\"rows\":200"));
    assert!(bj.contains("\"recalc_us\":"));
    assert!(bj.contains("\"estimated_speedup\":"));

    // 6. eval --set cell/formula edits persist into saved workbook and evaluate cleanly
    let edited_path = tmp.path().join("edited.xlsx");
    let edit_out = run_cli(&[
        "eval",
        sample_str,
        "--set",
        "Q4_Summary!A20=XLSX6_EDIT_MARKER",
        "--set",
        "Q4_Summary!B20==42100+7900",
        "--set",
        "Q4_Summary!C20=true",
        "--set",
        "Q4_Summary!D20=3.5",
        "--cell",
        "Q4_Summary!B20",
        "--out",
        edited_path.to_str().expect("edited utf8"),
    ]);
    assert!(
        edit_out.status.success(),
        "eval --set failed: {}",
        String::from_utf8_lossy(&edit_out.stderr)
    );
    assert!(String::from_utf8_lossy(&edit_out.stdout).contains("Q4_Summary!B20 = 50000"));
    let verify_edited = run_cli(&[
        "eval",
        edited_path.to_str().expect("edited utf8"),
        "--cell",
        "Q4_Summary!A20",
    ]);
    assert!(verify_edited.status.success());
    assert!(String::from_utf8_lossy(&verify_edited.stdout).contains("XLSX6_EDIT_MARKER"));
}
