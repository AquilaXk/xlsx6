#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::time::Instant;
use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{BorderKind, CellAddr, HAlign, PageMargins, PageSetup, SheetId, Style, VAlign};

fn build_pixel_parity_workbook() -> WorkbookEngine {
    let mut wb = WorkbookEngine::with_default_font("Executive Summary", "Liberation Sans", 11.0);
    wb.add_sheet("Segment Detail");
    wb.add_sheet("Phase 5 Quant");

    let banner_style = Style::new()
        .font("Liberation Sans", 15.0)
        .bold()
        .color("#FFFFFF")
        .fill("#1F497D")
        .align_h(HAlign::Left)
        .align_v(VAlign::Center);

    let subbanner_style = Style::new()
        .font("Liberation Sans", 10.0)
        .italic()
        .color("#334155")
        .fill("#E2E8F0")
        .align_h(HAlign::Left)
        .align_v(VAlign::Center);

    let kpi_hdr = Style::new()
        .font("Liberation Sans", 9.0)
        .bold()
        .color("#FFFFFF")
        .fill("#1F497D")
        .align_center()
        .border_all(BorderKind::Thin, "#1F497D");

    let kpi_money = Style::new()
        .font("Liberation Sans", 14.0)
        .bold()
        .color("#0F172A")
        .fill("#F8FAFC")
        .num_fmt("$#,##0")
        .align_center()
        .border_all(BorderKind::Thin, "#CBD5E1");

    let kpi_pct = Style::new()
        .font("Liberation Sans", 14.0)
        .bold()
        .color("#0F172A")
        .fill("#F8FAFC")
        .num_fmt("0.0%")
        .align_center()
        .border_all(BorderKind::Thin, "#CBD5E1");

    let tbl_hdr_left = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#FFFFFF")
        .fill("#1F497D")
        .align_h(HAlign::Left)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Thin, "#1F497D");

    let tbl_hdr_right = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#FFFFFF")
        .fill("#1F497D")
        .align_h(HAlign::Right)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Thin, "#1F497D");

    let tbl_hdr_center = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#FFFFFF")
        .fill("#1F497D")
        .align_center()
        .border_all(BorderKind::Thin, "#1F497D");

    let row_text_w = Style::new()
        .font("Liberation Sans", 11.0)
        .color("#0F172A")
        .align_h(HAlign::Left)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Thin, "#D9D9D9");

    let row_text_alt = row_text_w.clone().fill("#F2F5F9");

    let row_center_w = Style::new()
        .font("Liberation Sans", 11.0)
        .color("#0F172A")
        .align_center()
        .border_all(BorderKind::Thin, "#D9D9D9");

    let row_center_alt = row_center_w.clone().fill("#F2F5F9");

    let row_money_w = Style::new()
        .font("Liberation Sans", 11.0)
        .color("#0F172A")
        .num_fmt("$#,##0")
        .align_h(HAlign::Right)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Thin, "#D9D9D9");

    let row_money_alt = row_money_w.clone().fill("#F2F5F9");

    let row_int_w = Style::new()
        .font("Liberation Sans", 11.0)
        .color("#0F172A")
        .num_fmt("#,##0")
        .align_h(HAlign::Right)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Thin, "#D9D9D9");

    let row_int_alt = row_int_w.clone().fill("#F2F5F9");

    let row_pct_w = Style::new()
        .font("Liberation Sans", 11.0)
        .color("#0F172A")
        .num_fmt("0.0%")
        .align_h(HAlign::Right)
        .align_v(VAlign::Center)
        .border_all(BorderKind::Thin, "#D9D9D9");

    let row_pct_alt = row_pct_w.clone().fill("#F2F5F9");

    let badge_ok = Style::new()
        .font("Liberation Sans", 10.0)
        .bold()
        .color("#0F5132")
        .fill("#D1E7DD")
        .align_center()
        .border_all(BorderKind::Thin, "#D9D9D9");

    let badge_watch = Style::new()
        .font("Liberation Sans", 10.0)
        .bold()
        .color("#842029")
        .fill("#F8D7DA")
        .align_center()
        .border_all(BorderKind::Thin, "#D9D9D9");

    let total_label = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#0F172A")
        .fill("#E2E8F0")
        .align_h(HAlign::Left)
        .align_v(VAlign::Center)
        .border_top_bottom(BorderKind::Thin, "#1F497D", BorderKind::Double, "#1F497D");

    let total_money = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#0F172A")
        .fill("#E2E8F0")
        .num_fmt("$#,##0")
        .align_h(HAlign::Right)
        .align_v(VAlign::Center)
        .border_top_bottom(BorderKind::Thin, "#1F497D", BorderKind::Double, "#1F497D");

    let total_pct = Style::new()
        .font("Liberation Sans", 11.0)
        .bold()
        .color("#0F172A")
        .fill("#E2E8F0")
        .num_fmt("0.0%")
        .align_h(HAlign::Right)
        .align_v(VAlign::Center)
        .border_top_bottom(BorderKind::Thin, "#1F497D", BorderKind::Double, "#1F497D");

    let total_badge = Style::new()
        .font("Liberation Sans", 10.0)
        .bold()
        .color("#1F497D")
        .fill("#E2E8F0")
        .align_center()
        .border_top_bottom(BorderKind::Thin, "#1F497D", BorderKind::Double, "#1F497D");

    let segments = [
        ("Core Grid & Bitboards", 65_000, 61_500),
        ("Query Optimizer & CSE", 82_000, 79_200),
        ("DEFLATE & OOXML Codec", 54_000, 56_800),
        ("DX Fluent API & Undo", 38_000, 36_100),
        ("Visual Parity Harness", 29_000, 27_900),
        ("Fuzz & Security Gates", 32_000, 31_000),
    ];

    {
        let mut detail = wb.sheet_mut("Segment Detail").unwrap();
        detail
            .default_row_height(15.0)
            .show_grid_lines(true)
            .page_margins(PageMargins::default())
            .page_setup(PageSetup::landscape_fit_one_page())
            .col_widths(&[("A", 26.0), ("B", 16.0), ("C", 16.0)])
            .unwrap()
            .row_height(1, 22.0)
            .put_styled("A1", "Workstream", &tbl_hdr_left)
            .unwrap()
            .put_styled("B1", "Planned_USD", &tbl_hdr_right)
            .unwrap()
            .put_styled("C1", "Actual_USD", &tbl_hdr_right)
            .unwrap();

        for (idx, &(name, budget, actual)) in segments.iter().enumerate() {
            let r = (idx as u32) + 2;
            let alt = r % 2 == 1;
            detail
                .row_height(r, 20.0)
                .put_styled((r, 1), name, if alt { &row_text_alt } else { &row_text_w })
                .unwrap()
                .put_styled(
                    (r, 2),
                    budget,
                    if alt { &row_money_alt } else { &row_money_w },
                )
                .unwrap()
                .put_styled(
                    (r, 3),
                    actual,
                    if alt { &row_money_alt } else { &row_money_w },
                )
                .unwrap();
        }
    }

    {
        let mut sum = wb.sheet_mut("Executive Summary").unwrap();
        sum.default_row_height(15.0)
            .show_grid_lines(true)
            .page_margins(PageMargins::default())
            .page_setup(PageSetup::landscape_fit_one_page())
            .freeze_panes("A9")
            .unwrap()
            .col_widths(&[
                ("A", 26.0),
                ("B", 16.0),
                ("C", 16.0),
                ("D", 16.0),
                ("E", 14.0),
                ("F", 15.0),
            ])
            .unwrap()
            .row_height(1, 30.0)
            .row_height(2, 20.0)
            .row_height(3, 10.0)
            .row_height(4, 18.0)
            .row_height(5, 26.0)
            .row_height(7, 10.0)
            .row_height(8, 23.0)
            .merge_and_style(
                "A1:F1",
                "xlsx6 Clean-Room Engine - FY2026 Engineering Budget & Variance",
                &banner_style,
            )
            .unwrap()
            .merge_and_style(
                "A2:F2",
                "Cross-sheet calculated rollup with RFC 1951 DEFLATE & ECMA-376 style parity",
                &subbanner_style,
            )
            .unwrap()
            .merge_and_style("A4:B4", "Total Planned Budget", &kpi_hdr)
            .unwrap()
            .merge_and_style("C4:D4", "Total Actual Spend", &kpi_hdr)
            .unwrap()
            .merge_and_style("E4:F4", "Budget Utilization", &kpi_hdr)
            .unwrap()
            .merge_and_style("A5:B5", "=B15", &kpi_money)
            .unwrap()
            .merge_and_style("C5:D5", "=C15", &kpi_money)
            .unwrap()
            .merge_and_style("E5:F5", "=C15/B15", &kpi_pct)
            .unwrap()
            .put_styled("A8", "Engineering Workstream", &tbl_hdr_left)
            .unwrap()
            .put_styled("B8", "Planned", &tbl_hdr_right)
            .unwrap()
            .put_styled("C8", "Actual", &tbl_hdr_right)
            .unwrap()
            .put_styled("D8", "Variance", &tbl_hdr_right)
            .unwrap()
            .put_styled("E8", "Share", &tbl_hdr_right)
            .unwrap()
            .put_styled("F8", "Gate", &tbl_hdr_center)
            .unwrap();

        for (idx, &(name, _, actual_hint)) in segments.iter().enumerate() {
            let r = (idx as u32) + 9;
            let detail_r = (idx as u32) + 2;
            let alt = r % 2 == 0;
            let over = actual_hint > segments[idx].1;

            sum.row_height(r, 20.0)
                .put_styled((r, 1), name, if alt { &row_text_alt } else { &row_text_w })
                .unwrap()
                .put_styled(
                    (r, 2),
                    format!("=VLOOKUP(A{}, 'Segment Detail'!$A$2:$C$7, 2, FALSE)", r),
                    if alt { &row_money_alt } else { &row_money_w },
                )
                .unwrap()
                .put_styled(
                    (r, 3),
                    format!("='Segment Detail'!C{}", detail_r),
                    if alt { &row_money_alt } else { &row_money_w },
                )
                .unwrap()
                .put_styled(
                    (r, 4),
                    format!("=B{}-C{}", r, r),
                    if alt { &row_money_alt } else { &row_money_w },
                )
                .unwrap()
                .put_styled(
                    (r, 5),
                    format!("=C{}/SUM($C$9:$C$14)", r),
                    if alt { &row_pct_alt } else { &row_pct_w },
                )
                .unwrap()
                .put_styled(
                    (r, 6),
                    format!("=IF(D{}>=0, \"ON TRACK\", \"OVERRUN\")", r),
                    if over { &badge_watch } else { &badge_ok },
                )
                .unwrap();
        }

        sum.row_height(15, 24.0)
            .put_styled("A15", "Total Engineering Portfolio", &total_label)
            .unwrap()
            .put_styled("B15", "=SUM(B9:B14)", &total_money)
            .unwrap()
            .put_styled("C15", "=SUM(C9:C14)", &total_money)
            .unwrap()
            .put_styled("D15", "=SUM(D9:D14)", &total_money)
            .unwrap()
            .put_styled("E15", "=SUM(E9:E14)", &total_pct)
            .unwrap()
            .put_styled(
                "F15",
                "=IF(D15>=0, \"WITHIN BUDGET\", \"REVIEW\")",
                &total_badge,
            )
            .unwrap();
    }

    {
        let mut q = wb.sheet_mut("Phase 5 Quant").unwrap();
        q.default_row_height(15.0)
            .show_grid_lines(true)
            .page_margins(PageMargins::default())
            .page_setup(PageSetup::landscape_fit_one_page())
            .col_widths(&[("A", 28.0), ("B", 18.0), ("C", 18.0), ("D", 18.0)])
            .unwrap()
            .row_height(1, 28.0)
            .row_height(2, 19.0)
            .row_height(3, 10.0)
            .row_height(4, 22.0)
            .merge_and_style(
                "A1:D1",
                "Phase 5 Database, LU Matrix, Bond, Bessel & Inverse-CDF",
                &banner_style,
            )
            .unwrap()
            .merge_and_style(
                "A2:D2",
                "DSUM database criteria, LU MDETERM/MINVERSE, MUNIT, ACCRINT, BESSELJ, and T.INV.2T parity",
                &subbanner_style,
            )
            .unwrap()
            .put_styled("A4", "Formula Kernel", &tbl_hdr_left)
            .unwrap()
            .put_styled("B4", "Computed Metric", &tbl_hdr_right)
            .unwrap()
            .put_styled("C4", "Codec / Tag", &tbl_hdr_center)
            .unwrap()
            .put_styled("D4", "Verification", &tbl_hdr_center)
            .unwrap();

        let quant_rows: &[(&str, &str, bool, &str, &str)] = &[
            (
                "Median Workstream Spend",
                "=MEDIAN('Segment Detail'!C2:C7)",
                true,
                "=ROMAN(2026, 0)",
                "=IF(B5>40000, \"PASS\", \"CHECK\")",
            ),
            (
                "Monthly CapEx Annuity (PMT)",
                "=ABS(PMT(0.06/12, 60, 250000))",
                true,
                "=DEC2HEX(4095, 4)",
                "=IF(B6>4500, \"PASS\", \"CHECK\")",
            ),
            (
                "Q4 Delivery Workdays",
                "=NETWORKDAYS(DATE(2026,10,1), DATE(2026,12,31))",
                false,
                "=ROMAN(66, 0)",
                "=IF(B7=66, \"PASS\", \"CHECK\")",
            ),
            (
                "48-Bit Register XOR Check",
                "=BITXOR(BITLSHIFT(1024, 4), 4095)",
                false,
                "=BASE(20479, 16, 4)",
                "=IF(B8=20479, \"PASS\", \"CHECK\")",
            ),
            (
                "Semi-Annual Bond Accrual",
                "=ACCRINT(DATE(2026,1,1), DATE(2026,7,1), DATE(2026,4,1), 0.08, 10000, 2, 0)",
                true,
                "=DEC2HEX(200, 4)",
                "=IF(B9=200, \"PASS\", \"CHECK\")",
            ),
            (
                "Bessel J1(1.5) Scaled x10k",
                "=ROUND(BESSELJ(1.5, 1)*10000, 0)",
                false,
                "=BASE(5579, 16, 4)",
                "=IF(B10=5579, \"PASS\", \"CHECK\")",
            ),
            (
                "Student-t Quantile x1000",
                "=ROUND(T.INV.2T(0.05, 10)*1000, 0)",
                false,
                "=BASE(2228, 16, 4)",
                "=IF(B11=2228, \"PASS\", \"CHECK\")",
            ),
            (
                "Database DSUM Core Criteria",
                "=DSUM('Segment Detail'!A1:C7, \"Actual_USD\", 'Segment Detail'!A1:A2)",
                true,
                "=DEC2HEX(61500, 4)",
                "=IF(B12=61500, \"PASS\", \"CHECK\")",
            ),
            (
                "LU 3x3 Matrix Determinant",
                "=MDETERM({4,2,1;2,5,2;1,2,4})",
                false,
                "=ROMAN(51, 0)",
                "=IF(B13=51, \"PASS\", \"CHECK\")",
            ),
            (
                "LU Matrix Inverse Trace",
                "=ROUND(INDEX(MINVERSE({2,1;5,3}),1,1)+SUM(MUNIT(4)), 0)",
                false,
                "=ROMAN(7, 0)",
                "=IF(B14=7, \"PASS\", \"CHECK\")",
            ),
        ];

        for (i, &(label, f_num, is_money, f_tag, f_gate)) in quant_rows.iter().enumerate() {
            let r = (i as u32) + 5;
            let alt = r % 2 == 0;
            let num_st = match (is_money, alt) {
                (true, true) => &row_money_alt,
                (true, false) => &row_money_w,
                (false, true) => &row_int_alt,
                (false, false) => &row_int_w,
            };
            q.row_height(r, 20.0)
                .put_styled((r, 1), label, if alt { &row_text_alt } else { &row_text_w })
                .unwrap()
                .put_styled((r, 2), f_num, num_st)
                .unwrap()
                .put_styled(
                    (r, 3),
                    f_tag,
                    if alt { &row_center_alt } else { &row_center_w },
                )
                .unwrap()
                .put_styled((r, 4), f_gate, &badge_ok)
                .unwrap();
        }
    }

    wb
}

fn run_phase5_benchmark() {
    let mut eng = WorkbookEngine::new("Bench");
    let s0 = SheetId(0);
    let n = 1200u32;
    for r in 1..=n {
        eng.set(s0, (r, 1), ((r % 97) + 1) as i64).unwrap();
    }
    for r in 1..=n {
        eng.set(
            s0,
            (r, 2),
            format!("=A{}/SUM($A$1:$A${}) + MEDIAN($A$1:$A$100)*0.0001", r, n),
        )
        .unwrap();
    }
    eng.set(s0, (n + 1, 2), format!("=SUM(B1:B{})", n)).unwrap();

    let mut samples_us = Vec::new();
    for iter in 0..7 {
        let t0 = Instant::now();
        eng.set(s0, (1, 1), (10 + iter) as i64).unwrap();
        let elapsed = t0.elapsed().as_micros();
        if iter >= 2 {
            samples_us.push(elapsed);
        }
    }
    samples_us.sort();
    let stats = eng.last_query_stats();
    let xlsx_bytes = eng.to_xlsx_bytes();
    println!(
        "PHASE5_BENCH: n={} recalc_median_us={} range_us=[{}..{}] check_val={:?} cse_hits={} zone_fast={} xlsx_deflate_bytes={}",
        n,
        samples_us[2],
        samples_us[0],
        samples_us[4],
        eng.get_value(s0, CellAddr::new(n + 1, 2).unwrap()),
        stats.cse_hits,
        stats.zone_stripes_fast,
        xlsx_bytes.len()
    );
}

fn main() {
    let out_path = env::args()
        .nth(1)
        .expect("usage: cargo run --release --example render_parity_and_bench -- <out.xlsx>");

    run_phase5_benchmark();

    let wb = build_pixel_parity_workbook();
    let bytes = wb.to_xlsx_bytes();
    fs::write(&out_path, &bytes).expect("failed to write Phase 5 parity xlsx");
    println!(
        "Wrote Phase 5 pixel-parity workbook ({} bytes, stats={:?}) to {}",
        bytes.len(),
        wb.last_query_stats(),
        out_path
    );
}
