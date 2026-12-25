use xlsx6::edit::{ChartAxisSpec, ChartKind, ChartSeriesSpec, ChartSpec, LegendPlacement};
use xlsx6::{
    AutoFilterSpec, BorderKind, CellAddr, CellNote, CellRect, CfRule, CfRuleKind, Cfvo, ColorSpec,
    ConditionalFormattingBlock, DataBarAxisPosition, DataBarSpec, DiscreteFilters,
    FilterColumnPredicate, FilterColumnSpec, HAlign, IconSetKind, IconSetSpec, SheetId, Sqref,
    Style, WorkbookEngine,
};

pub(crate) fn c_addr(row: u32, col: u16) -> CellAddr {
    CellAddr {
        row: row.max(1),
        col: col.max(1),
    }
}

pub(crate) fn c_rect(r1: u32, c1: u16, r2: u32, c2: u16) -> CellRect {
    CellRect {
        min_row: r1.min(r2).max(1),
        min_col: c1.min(c2).max(1),
        max_row: r1.max(r2).max(1),
        max_col: c1.max(c2).max(1),
    }
}

/// Builds the default revenue KPI dashboard workbook preset with conditional formatting and FX rates.
pub fn build_revenue_kpi_workbook() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new("KPI_Board");
    let s0 = SheetId(0);
    let _ = wb.set_freeze_panes(s0, "A2");
    wb.set_col_width(s0, 1, 1, 13.5);
    wb.set_col_width(s0, 2, 5, 11.5);
    wb.set_col_width(s0, 6, 6, 12.0);
    wb.set_row_height(s0, 1, 20.0);

    let hdr_st = Style::new()
        .bold()
        .fill("#0F172A")
        .color("#F8FAFC")
        .align_center()
        .border_top_bottom(BorderKind::Thin, "#0F172A", BorderKind::Medium, "#1E293B");
    let headers = [
        "Region",
        "Q1_Rev",
        "Q2_Rev",
        "H1_Total",
        "YoY_Delta",
        "Share",
    ];
    for (idx, title) in headers.iter().enumerate() {
        let addr = c_addr(1, (idx + 1) as u16);
        let _ = wb.set_styled(s0, addr, *title, &hdr_st);
    }

    let num_st = Style::new().num_fmt("#,##0").align_h(HAlign::Right);
    let tot_cell_st = Style::new()
        .bold()
        .num_fmt("#,##0")
        .fill("#EFF6FF")
        .color("#1E3A8A")
        .align_h(HAlign::Right);
    let delta_st = Style::new()
        .num_fmt("+#,##0;-#,##0;0")
        .align_h(HAlign::Right);
    let pct_st = Style::new().num_fmt("0.0%").align_h(HAlign::Right);
    let region_st = Style::new().bold().color("#0F172A");

    let rows: [(&str, f64, f64, f64); 5] = [
        ("Seoul", 1420.0, 1680.0, 260.0),
        ("Busan", 860.0, 790.0, -70.0),
        ("Tokyo", 1250.0, 1490.0, 240.0),
        ("Berlin", 940.0, 880.0, -60.0),
        ("Austin", 1110.0, 1390.0, 280.0),
    ];
    for (i, (name, q1, q2, delta)) in rows.iter().enumerate() {
        let r = (i + 2) as u32;
        let _ = wb.set_styled(s0, c_addr(r, 1), *name, &region_st);
        let _ = wb.set_styled(s0, c_addr(r, 2), *q1, &num_st);
        let _ = wb.set_styled(s0, c_addr(r, 3), *q2, &num_st);
        let _ = wb.set_styled(
            s0,
            c_addr(r, 4),
            format!("=SUM(B{}:C{})", r, r),
            &tot_cell_st,
        );
        let _ = wb.set_styled(s0, c_addr(r, 5), *delta, &delta_st);
        let _ = wb.set_styled(s0, c_addr(r, 6), format!("=D{}/$D$7", r), &pct_st);
    }

    let sum_lbl_st = Style::new().bold().fill("#F1F5F9").border_top_bottom(
        BorderKind::Thin,
        "#334155",
        BorderKind::Double,
        "#0F172A",
    );
    let sum_num_st = Style::new()
        .bold()
        .num_fmt("#,##0")
        .fill("#F1F5F9")
        .align_h(HAlign::Right)
        .border_top_bottom(BorderKind::Thin, "#334155", BorderKind::Double, "#0F172A");
    let sum_pct_st = Style::new()
        .bold()
        .num_fmt("0.0%")
        .fill("#F1F5F9")
        .align_h(HAlign::Right)
        .border_top_bottom(BorderKind::Thin, "#334155", BorderKind::Double, "#0F172A");

    let _ = wb.set_styled(s0, c_addr(7, 1), "Total", &sum_lbl_st);
    let _ = wb.set_styled(s0, c_addr(7, 2), "=SUM(B2:B6)", &sum_num_st);
    let _ = wb.set_styled(s0, c_addr(7, 3), "=SUM(C2:C6)", &sum_num_st);
    let _ = wb.set_styled(s0, c_addr(7, 4), "=SUM(D2:D6)", &sum_num_st);
    let _ = wb.set_styled(s0, c_addr(7, 5), "=SUM(E2:E6)", &sum_num_st);
    let _ = wb.set_styled(s0, c_addr(7, 6), "=SUM(F2:F6)", &sum_pct_st);

    let kpi_lbl = Style::new().bold().fill("#F8FAFC").color("#334155");
    let kpi_val = Style::new()
        .bold()
        .num_fmt("[Color10]#,##0")
        .fill("#ECFDF5")
        .align_h(HAlign::Right)
        .border_all(BorderKind::Thin, "#10B981");
    let _ = wb.set_styled(s0, c_addr(9, 1), "Peak_H1", &kpi_lbl);
    let _ = wb.set_styled(s0, c_addr(9, 2), "=MAX(D2:D6)", &kpi_val);
    let _ = wb.set_styled(s0, c_addr(9, 3), "Tokyo_H1", &kpi_lbl);
    let _ = wb.set_styled(
        s0,
        c_addr(9, 4),
        "=XLOOKUP(\"Tokyo\",A2:A6,D2:D6,0)",
        &kpi_val,
    );
    let _ = wb.set_styled(s0, c_addr(9, 5), "Median_H1", &kpi_lbl);
    let _ = wb.set_styled(s0, c_addr(9, 6), "=MEDIAN(D2:D6)", &kpi_val);

    let mut db = DataBarSpec::new(Cfvo::min(), Cfvo::max(), ColorSpec::Argb(0xFF3B_82F6));
    db.negative_fill_color = Some(ColorSpec::Argb(0xFFEF_4444));
    db.border_color = Some(ColorSpec::Argb(0xFF1D_4ED8));
    db.axis_position = DataBarAxisPosition::Midpoint;
    db.axis_color = Some(ColorSpec::Argb(0xFF64_748B));
    let _ = wb.add_conditional_formatting(
        s0,
        ConditionalFormattingBlock::new(
            Sqref::single(c_rect(2, 5, 6, 5)),
            vec![CfRule::new(1, CfRuleKind::DataBar(db), None)],
        ),
    );

    let icons = IconSetSpec::default_for(IconSetKind::Arrows3);
    let _ = wb.add_conditional_formatting(
        s0,
        ConditionalFormattingBlock::new(
            Sqref::single(c_rect(2, 6, 6, 6)),
            vec![CfRule::new(2, CfRuleKind::IconSet(icons), None)],
        ),
    );

    let _ = wb.set_cell_note(
        s0,
        c_addr(7, 4),
        CellNote::plain("Audit", "Consolidated H1 revenue verified via xlsx6 Wasm"),
    );

    let _ = wb.upsert_chart(ChartSpec {
        id: "chart_h1_revenue".to_owned(),
        title: Some("H1 Revenue by Region".to_owned()),
        kind: ChartKind::BarClustered,
        anchor_sheet: s0,
        anchor_rect: c_rect(11, 1, 21, 6),
        width_px: 460.0,
        height_px: 240.0,
        x_axis: ChartAxisSpec::default(),
        y_axis: ChartAxisSpec::default(),
        legend: LegendPlacement::Bottom,
        series: vec![
            ChartSeriesSpec {
                name: "Q1_Rev".to_owned(),
                categories_range: Some((s0, c_rect(2, 1, 6, 1))),
                values_range: (s0, c_rect(2, 2, 6, 2)),
                x_values_range: None,
                color: Some(ColorSpec::Argb(0xFF25_63EB)),
                show_data_labels: false,
                trendline: None,
            },
            ChartSeriesSpec {
                name: "Q2_Rev".to_owned(),
                categories_range: Some((s0, c_rect(2, 1, 6, 1))),
                values_range: (s0, c_rect(2, 3, 6, 3)),
                x_values_range: None,
                color: Some(ColorSpec::Argb(0xFF10_B981)),
                show_data_labels: false,
                trendline: None,
            },
        ],
    });

    let s1 = wb.add_sheet("FX_Rates");
    wb.set_col_width(s1, 1, 3, 13.0);
    let _ = wb.set_styled(s1, c_addr(1, 1), "Currency", &hdr_st);
    let _ = wb.set_styled(s1, c_addr(1, 2), "USD_Rate", &hdr_st);
    let _ = wb.set_styled(s1, c_addr(1, 3), "Sample_Conv", &hdr_st);
    for (idx, (ccy, rate)) in [("KRW", 1385.0), ("JPY", 152.4), ("EUR", 0.92)]
        .iter()
        .enumerate()
    {
        let r = (idx + 2) as u32;
        let _ = wb.set_styled(s1, c_addr(r, 1), *ccy, &region_st);
        let _ = wb.set_styled(
            s1,
            c_addr(r, 2),
            *rate,
            &Style::new().num_fmt("0.00").align_h(HAlign::Right),
        );
        let _ = wb.set_styled(s1, c_addr(r, 3), format!("=ROUND(1000*B{},1)", r), &num_st);
    }

    wb.clear_undo_history();
    wb
}

/// Builds an operations workbook preset showcasing auto-filtering, borders, and `SUBTOTAL` formulas.
pub fn build_autofilter_ops_workbook(filter_active: bool) -> WorkbookEngine {
    let mut wb = WorkbookEngine::new("Filter_Grid");
    let s0 = SheetId(0);
    wb.set_col_width(s0, 1, 2, 12.5);
    wb.set_col_width(s0, 3, 5, 11.5);
    wb.set_col_width(s0, 6, 6, 11.5);

    let hdr_st = Style::new()
        .bold()
        .fill("#1E293B")
        .color("#FFFFFF")
        .align_center();
    for (i, h) in ["Tier", "Module", "Units", "Price", "Subtotal", "Border"]
        .iter()
        .enumerate()
    {
        let _ = wb.set_styled(s0, c_addr(1, (i + 1) as u16), *h, &hdr_st);
    }

    let items: [(&str, &str, f64, f64, BorderKind, &str); 6] = [
        (
            "Core",
            "Grid_Engine",
            42.0,
            120.0,
            BorderKind::Thin,
            "#334155",
        ),
        (
            "Legacy",
            "Old_Macro",
            10.0,
            45.0,
            BorderKind::Dashed,
            "#1D4ED8",
        ),
        (
            "Core",
            "Formula_AST",
            65.0,
            150.0,
            BorderKind::Medium,
            "#0F172A",
        ),
        (
            "Sandbox",
            "Temp_Adapter",
            14.0,
            60.0,
            BorderKind::Dotted,
            "#15803D",
        ),
        (
            "Core",
            "Pixel_Canvas",
            50.0,
            140.0,
            BorderKind::Thick,
            "#991B1B",
        ),
        (
            "Core",
            "OOXML_Zip64",
            38.0,
            110.0,
            BorderKind::Double,
            "#1E3A8A",
        ),
    ];
    let num_st = Style::new().num_fmt("#,##0").align_h(HAlign::Right);
    for (idx, (tier, name, units, price, bkind, bcol)) in items.iter().enumerate() {
        let r = (idx + 2) as u32;
        let _ = wb.set(s0, c_addr(r, 1), *tier);
        let _ = wb.set(s0, c_addr(r, 2), *name);
        let _ = wb.set_styled(s0, c_addr(r, 3), *units, &num_st);
        let _ = wb.set_styled(s0, c_addr(r, 4), *price, &num_st);
        let _ = wb.set_styled(s0, c_addr(r, 5), format!("=C{}*D{}", r, r), &num_st);
        let bst = Style::new().align_center().border_all(*bkind, bcol);
        let _ = wb.set_styled(s0, c_addr(r, 6), format!("{:?}", bkind), &bst);
    }

    let mut af = AutoFilterSpec::new(c_rect(1, 1, 7, 5));
    if filter_active {
        af.columns.push(FilterColumnSpec::new(
            0,
            FilterColumnPredicate::Values(DiscreteFilters {
                blank: false,
                values: vec!["Core".to_owned()],
                date_groups: Vec::new(),
            }),
        ));
    }
    let _ = wb.set_auto_filter(s0, af);
    let _ = wb.apply_auto_filter(s0);

    let sub_lbl = Style::new().bold().fill("#EFF6FF").color("#1D4ED8");
    let sub_val = Style::new()
        .bold()
        .num_fmt("#,##0")
        .fill("#EFF6FF")
        .align_h(HAlign::Right)
        .border_top_bottom(BorderKind::Thin, "#1D4ED8", BorderKind::Double, "#1D4ED8");
    let _ = wb.set_styled(s0, c_addr(9, 1), "Visible_Rows", &sub_lbl);
    let _ = wb.set_styled(s0, c_addr(9, 2), "=SUBTOTAL(103,B2:B7)", &sub_val);
    let _ = wb.set_styled(s0, c_addr(9, 4), "Visible_Sum", &sub_lbl);
    let _ = wb.set_styled(s0, c_addr(9, 5), "=SUBTOTAL(109,E2:E7)", &sub_val);

    wb.clear_undo_history();
    wb
}

/// Builds a quantitative finance workbook preset featuring `FORECAST.ETS`, financial functions, and dynamic array spills.
pub fn build_finance_ets_workbook() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new("Quant_ETS");
    let s0 = SheetId(0);
    let _ = wb.set_freeze_panes(s0, "A2");
    wb.set_col_width(s0, 1, 6, 12.5);

    let hdr_st = Style::new()
        .bold()
        .fill("#064E3B")
        .color("#ECFDF5")
        .align_center();
    for (i, h) in [
        "Period",
        "ARR_Actual",
        "Model",
        "Metric",
        "Result",
        "Spill_2D",
    ]
    .iter()
    .enumerate()
    {
        let _ = wb.set_styled(s0, c_addr(1, (i + 1) as u16), *h, &hdr_st);
    }

    let num_st = Style::new().num_fmt("#,##0.00").align_h(HAlign::Right);
    let hist = [120.0, 138.0, 156.0, 175.0, 193.0, 212.0];
    for (idx, val) in hist.iter().enumerate() {
        let r = (idx + 2) as u32;
        let _ = wb.set(s0, c_addr(r, 1), (idx + 1) as f64);
        let _ = wb.set_styled(s0, c_addr(r, 2), *val, &num_st);
        let _ = wb.set(s0, c_addr(r, 3), "Observed");
    }
    let ets_st = Style::new()
        .bold()
        .num_fmt("#,##0.00")
        .fill("#ECFDF5")
        .color("#047857")
        .align_h(HAlign::Right)
        .border_all(BorderKind::Thin, "#10B981");
    let _ = wb.set(s0, c_addr(8, 1), 7.0);
    let _ = wb.set_styled(
        s0,
        c_addr(8, 2),
        "=ROUND(FORECAST.ETS(A8,B2:B7,A2:A7,0),2)",
        &ets_st,
    );
    let _ = wb.set(s0, c_addr(8, 3), "ETS_Forecast");

    let lbl_st = Style::new().bold().fill("#F8FAFC");
    let _ = wb.set_styled(s0, c_addr(2, 4), "PRICEDISC", &lbl_st);
    let _ = wb.set_styled(
        s0,
        c_addr(2, 5),
        "=ROUND(PRICEDISC(DATE(2026,1,1),DATE(2026,7,1),0.045,100,2),3)",
        &num_st,
    );
    let _ = wb.set_styled(s0, c_addr(3, 4), "YIELDDISC_%", &lbl_st);
    let _ = wb.set_styled(
        s0,
        c_addr(3, 5),
        "=ROUND(YIELDDISC(DATE(2026,1,1),DATE(2026,7,1),97.75,100,2)*100,3)",
        &num_st,
    );
    let _ = wb.set_styled(s0, c_addr(4, 4), "Monthly_PMT", &lbl_st);
    let _ = wb.set_styled(
        s0,
        c_addr(4, 5),
        "=ROUND(PMT(0.048/12,36,-10000),2)",
        &num_st,
    );
    let _ = wb.set_styled(s0, c_addr(5, 4), "CJK_LENB", &lbl_st);
    let _ = wb.set_styled(s0, c_addr(5, 5), "=LENB(\"한글AB\")", &num_st);
    let _ = wb.set_styled(s0, c_addr(6, 4), "Spill_Sum", &lbl_st);
    let _ = wb.set_styled(s0, c_addr(6, 5), "=SUM(F2:F6)", &ets_st);

    let _ = wb.set(s0, c_addr(2, 6), "=SEQUENCE(5,1,100,25)");
    wb.clear_undo_history();
    wb
}
