use std::fmt::Write as _;

use xlsx6_formula::fn_registry::EXCEL_FN_CATALOG;
use xlsx6_grid::{
    argb_to_rgb_hex, set_wasm_host_unix_ms, AutoFilterSpec, BorderKind, CellAddr, CellRect,
    CellValue, CfRule, CfRuleKind, Cfvo, ColorSpec, ConditionalFormattingBlock,
    DataBarAxisPosition, DataBarSpec, DiscreteFilters, FillSpec, FilterColumnPredicate,
    FilterColumnSpec, GridLocaleId, HAlign, IconSetKind, IconSetSpec, SheetId, Sqref, Style,
};

use crate::actions::EditorAction;
use crate::csv_codec::CsvEncoding;
use crate::json_bridge::{
    decode_action_batch_json, decode_editor_action_json, encode_action_batch_json,
    encode_editor_action_json, JsonCodec, JsonValue,
};
use crate::pixel_rasterizer::{
    rasterize_pixel_canvas_scene, PixelCanvasConfig, PixelCanvasScene, RgbaFrameBuffer,
};
use crate::validation_notes::CellNote;
use crate::{EngineError, WorkbookEngine};

#[derive(Debug, Clone)]
pub struct WasmBridgeReply {
    pub ok: bool,
    pub json: String,
    pub rgba_width: u32,
    pub rgba_height: u32,
    pub rgba: Vec<u8>,
    pub binary: Vec<u8>,
}

pub struct WasmDemoSession {
    pub engine: WorkbookEngine,
    pub active_sheet: SheetId,
    pub active_cell: CellAddr,
    pub selection_rect: CellRect,
    pub viewport_rows: u32,
    pub viewport_cols: u16,
    pub scroll_row: u32,
    pub scroll_col: u16,
    pub dpi_scale: u32,
    pub show_formulas: bool,
    pub show_gridlines: bool,
    pub show_headers: bool,
    pub preset_id: String,
    pub filter_active: bool,
    pub last_action_json: String,
}

impl Default for WasmDemoSession {
    fn default() -> Self {
        Self::from_preset("revenue_kpi")
    }
}

fn c_addr(row: u32, col: u16) -> CellAddr {
    CellAddr {
        row: row.max(1),
        col: col.max(1),
    }
}

fn c_rect(r1: u32, c1: u16, r2: u32, c2: u16) -> CellRect {
    CellRect {
        min_row: r1.min(r2).max(1),
        min_col: c1.min(c2).max(1),
        max_row: r1.max(r2).max(1),
        max_col: c1.max(c2).max(1),
    }
}

fn json_num(v: &JsonValue) -> Option<f64> {
    match v {
        JsonValue::Number(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn json_escape_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

fn write_opt_json_str(buf: &mut String, val: Option<&str>) {
    match val {
        Some(s) => {
            buf.push('"');
            buf.push_str(&json_escape_str(s));
            buf.push('"');
        }
        None => buf.push_str("null"),
    }
}

pub fn locale_to_code(loc: GridLocaleId) -> &'static str {
    match loc {
        GridLocaleId::KoKr => "ko-KR",
        GridLocaleId::JaJp => "ja-JP",
        GridLocaleId::DeDe | GridLocaleId::DeAt | GridLocaleId::DeCh => "de-DE",
        GridLocaleId::FrFr | GridLocaleId::FrCa | GridLocaleId::FrCh => "fr-FR",
        GridLocaleId::EsEs | GridLocaleId::EsMx | GridLocaleId::EsAr => "es-ES",
        _ => "en-US",
    }
}

pub fn parse_locale_code(code: &str) -> GridLocaleId {
    match code.trim() {
        "ko-KR" | "ko" => GridLocaleId::KoKr,
        "ja-JP" | "ja" => GridLocaleId::JaJp,
        "de-DE" | "de" => GridLocaleId::DeDe,
        "fr-FR" | "fr" => GridLocaleId::FrFr,
        "es-ES" | "es" => GridLocaleId::EsEs,
        _ => GridLocaleId::EnUs,
    }
}

fn build_revenue_kpi_workbook() -> WorkbookEngine {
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

fn build_autofilter_ops_workbook(filter_active: bool) -> WorkbookEngine {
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

fn build_finance_ets_workbook() -> WorkbookEngine {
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

impl WasmDemoSession {
    pub fn from_preset(preset_id: &str) -> Self {
        let (engine, norm_id, filter_active) = match preset_id {
            "autofilter_ops" => (build_autofilter_ops_workbook(true), "autofilter_ops", true),
            "finance_ets" => (build_finance_ets_workbook(), "finance_ets", false),
            _ => (build_revenue_kpi_workbook(), "revenue_kpi", false),
        };
        let init_cell = match norm_id {
            "autofilter_ops" => c_addr(9, 5),
            "finance_ets" => c_addr(8, 2),
            _ => c_addr(2, 4),
        };
        let init_action = EditorAction::SetActiveSelection {
            sheet: SheetId(0),
            active_cell: init_cell,
            selection_rect: CellRect::single(init_cell),
        };
        let last_action_json = encode_editor_action_json(&init_action);
        Self {
            engine,
            active_sheet: SheetId(0),
            active_cell: init_cell,
            selection_rect: CellRect::single(init_cell),
            viewport_rows: 10,
            viewport_cols: 6,
            scroll_row: 0,
            scroll_col: 0,
            dpi_scale: 1,
            show_formulas: false,
            show_gridlines: true,
            show_headers: true,
            preset_id: norm_id.to_owned(),
            filter_active,
            last_action_json,
        }
    }

    pub fn viewport_rect(&self) -> CellRect {
        let r0 = 1 + self.scroll_row;
        let c0 = 1 + self.scroll_col;
        c_rect(
            r0,
            c0,
            r0 + self.viewport_rows.max(4) - 1,
            c0 + self.viewport_cols.max(3) - 1,
        )
    }

    pub fn canvas_config(&self) -> PixelCanvasConfig {
        PixelCanvasConfig {
            dpi_scale: self.dpi_scale.clamp(1, 2),
            show_headers: self.show_headers,
            show_gridlines_override: Some(self.show_gridlines),
            show_formulas: self.show_formulas,
            show_notes_indicators: true,
            active_selection: Some((self.active_cell, self.selection_rect)),
            scroll_row_offset: self.scroll_row,
            scroll_col_offset: self.scroll_col,
            ..PixelCanvasConfig::default()
        }
    }

    pub fn build_scene_and_rgba(
        &mut self,
    ) -> Result<(PixelCanvasScene, RgbaFrameBuffer), EngineError> {
        let rect = self.viewport_rect();
        let cfg = self.canvas_config();
        let scene = self
            .engine
            .build_pixel_canvas_scene(self.active_sheet, rect, cfg)?;
        let fb = rasterize_pixel_canvas_scene(&scene);
        Ok((scene, fb))
    }

    fn apply_toggle_filter(&mut self) -> Result<(), EngineError> {
        let sid = self.active_sheet;
        if let Some(existing) = self.engine.auto_filter(sid)?.cloned() {
            let mut next = existing;
            if next.columns.is_empty() {
                let mut distinct: Vec<String> = Vec::new();
                let r_start = next.range.min_row + 1;
                for r in r_start..=next.range.max_row {
                    if let Ok(fc) = self
                        .engine
                        .get_formatted_cell(sid, c_addr(r, next.range.min_col))
                    {
                        let t = fc.text.trim().to_owned();
                        if !t.is_empty() && !distinct.contains(&t) {
                            distinct.push(t);
                        }
                    }
                }
                if let Some(first_val) = distinct.into_iter().next() {
                    next.columns.push(FilterColumnSpec::new(
                        0,
                        FilterColumnPredicate::Values(DiscreteFilters {
                            blank: false,
                            values: vec![first_val],
                            date_groups: Vec::new(),
                        }),
                    ));
                }
                self.filter_active = true;
            } else {
                next.columns.clear();
                self.filter_active = false;
            }
            self.engine.set_auto_filter(sid, next)?;
            self.engine.apply_auto_filter(sid)?;
        } else {
            let mut af = AutoFilterSpec::new(c_rect(1, 1, 7, 6));
            af.columns.push(FilterColumnSpec::new(
                0,
                FilterColumnPredicate::Values(DiscreteFilters {
                    blank: false,
                    values: vec!["Seoul".to_owned(), "Tokyo".to_owned(), "Austin".to_owned()],
                    date_groups: Vec::new(),
                }),
            ));
            self.filter_active = true;
            self.engine.set_auto_filter(sid, af)?;
            self.engine.apply_auto_filter(sid)?;
        }
        Ok(())
    }

    fn handle_hit_test(&mut self, px_x: i32, px_y: i32, extend: bool) -> Result<bool, EngineError> {
        let rect = self.viewport_rect();
        let cfg = self.canvas_config();
        let scene = self
            .engine
            .build_pixel_canvas_scene(self.active_sheet, rect, cfg)?;
        let s = scene.dpi_scale.max(1) as i32;

        for cell in &scene.cells {
            if cell.autofilter_button.is_some() {
                let btn = 12 * s;
                let bx = cell.x + cell.width - btn - 2 * s;
                let by = cell.y + (cell.height - btn) / 2;
                if px_x >= bx && px_x < bx + btn && px_y >= by && px_y < by + btn {
                    self.apply_toggle_filter()?;
                    return Ok(true);
                }
            }
        }

        if scene.show_headers {
            if px_y >= 0 && px_y < scene.origin_y && px_x >= scene.origin_x {
                for col_slot in &scene.cols {
                    if px_x >= col_slot.start_px && px_x < col_slot.start_px + col_slot.size_px {
                        let col = (col_slot.index as u16).max(1);
                        let min_r = scene.rows.first().map(|r| r.index).unwrap_or(1).max(1);
                        let max_r = scene
                            .rows
                            .last()
                            .map(|r| r.index)
                            .unwrap_or(min_r)
                            .max(min_r);
                        self.active_cell = c_addr(min_r, col);
                        self.selection_rect = c_rect(min_r, col, max_r, col);
                        return Ok(false);
                    }
                }
            }
            if px_x >= 0 && px_x < scene.origin_x && px_y >= scene.origin_y {
                for row_slot in &scene.rows {
                    if px_y >= row_slot.start_px && px_y < row_slot.start_px + row_slot.size_px {
                        let row = row_slot.index.max(1);
                        let min_c = scene
                            .cols
                            .first()
                            .map(|c| c.index as u16)
                            .unwrap_or(1)
                            .max(1);
                        let max_c = scene
                            .cols
                            .last()
                            .map(|c| c.index as u16)
                            .unwrap_or(min_c)
                            .max(min_c);
                        self.active_cell = c_addr(row, min_c);
                        self.selection_rect = c_rect(row, min_c, row, max_c);
                        return Ok(false);
                    }
                }
            }
        }

        for cell in &scene.cells {
            if px_x >= cell.x
                && px_x < cell.x + cell.width
                && px_y >= cell.y
                && px_y < cell.y + cell.height
            {
                let hit_addr = c_addr(cell.row, cell.col);
                if extend {
                    self.selection_rect = c_rect(
                        self.active_cell.row,
                        self.active_cell.col,
                        hit_addr.row,
                        hit_addr.col,
                    );
                } else {
                    self.active_cell = hit_addr;
                    self.selection_rect = CellRect::single(hit_addr);
                }
                let act = EditorAction::SetActiveSelection {
                    sheet: self.active_sheet,
                    active_cell: self.active_cell,
                    selection_rect: self.selection_rect,
                };
                self.last_action_json = encode_editor_action_json(&act);
                return Ok(false);
            }
        }
        Ok(false)
    }

    pub fn execute_json_command(&mut self, req_json: &str, binary_in: &[u8]) -> WasmBridgeReply {
        let parsed = match JsonValue::parse(req_json) {
            Ok(v) => v,
            Err(e) => return self.error_reply(&format!("invalid command JSON: {}", e)),
        };
        let obj = match parsed.as_obj() {
            Ok(o) => o,
            Err(_) => return self.error_reply("command payload must be a JSON object"),
        };

        if let Some(ms) = obj.get("clock_ms").and_then(json_num) {
            if ms > 0.0 {
                set_wasm_host_unix_ms(ms as u64);
            }
        }

        let cmd = obj
            .get("cmd")
            .and_then(|v| v.as_str().ok())
            .unwrap_or("state");

        match cmd {
            "init" | "state" => self.state_reply(None),
            "load_preset" => {
                let preset = obj
                    .get("preset")
                    .and_then(|v| v.as_str().ok())
                    .unwrap_or("revenue_kpi");
                let keep_dpi = self.dpi_scale;
                let keep_loc = self.engine.locale();
                *self = Self::from_preset(preset);
                self.dpi_scale = keep_dpi;
                self.engine.set_locale(keep_loc);
                self.state_reply(None)
            }
            "select" => {
                if let Some(addr_v) = obj.get("addr") {
                    if let Ok(a) = CellAddr::from_json(addr_v) {
                        self.active_cell = a;
                        self.selection_rect = CellRect::single(a);
                    }
                }
                if let Some(range_v) = obj.get("range") {
                    if let Ok(r) = CellRect::from_json(range_v) {
                        self.selection_rect = r;
                    }
                }
                let act = EditorAction::SetActiveSelection {
                    sheet: self.active_sheet,
                    active_cell: self.active_cell,
                    selection_rect: self.selection_rect,
                };
                self.last_action_json = encode_editor_action_json(&act);
                self.state_reply(None)
            }
            "hit_test" => {
                let x = obj.get("x").and_then(json_num).unwrap_or(0.0_f64).round() as i32;
                let y = obj.get("y").and_then(json_num).unwrap_or(0.0_f64).round() as i32;
                let extend = obj
                    .get("extend")
                    .and_then(|v| v.as_bool().ok())
                    .unwrap_or(false);
                if let Err(e) = self.handle_hit_test(x, y, extend) {
                    return self.state_reply(Some(&format!("{:?}", e)));
                }
                self.state_reply(None)
            }
            "set_view" => {
                if let Some(dpi) = obj.get("dpi_scale").and_then(json_num) {
                    self.dpi_scale = (dpi as u32).clamp(1, 2);
                }
                if let Some(sf) = obj.get("show_formulas").and_then(|v| v.as_bool().ok()) {
                    self.show_formulas = sf;
                }
                if let Some(sg) = obj.get("show_gridlines").and_then(|v| v.as_bool().ok()) {
                    self.show_gridlines = sg;
                }
                if let Some(sh) = obj.get("show_headers").and_then(|v| v.as_bool().ok()) {
                    self.show_headers = sh;
                }
                if let Some(vr) = obj.get("viewport_rows").and_then(json_num) {
                    self.viewport_rows = (vr as u32).clamp(5, 24);
                }
                if let Some(vc) = obj.get("viewport_cols").and_then(json_num) {
                    self.viewport_cols = (vc as u16).clamp(3, 12);
                }
                if let Some(sr) = obj.get("scroll_row").and_then(json_num) {
                    self.scroll_row = (sr.max(0.0_f64) as u32).min(500);
                }
                if let Some(sc) = obj.get("scroll_col").and_then(json_num) {
                    self.scroll_col = (sc.max(0.0_f64) as u16).min(100);
                }
                if let Some(si) = obj.get("sheet_idx").and_then(json_num) {
                    let idx = si.max(0.0_f64) as usize;
                    if idx < self.engine.sheet_count() {
                        self.active_sheet = SheetId(idx as u16);
                        self.active_cell = c_addr(1, 1);
                        self.selection_rect = CellRect::single(self.active_cell);
                    }
                }
                self.state_reply(None)
            }
            "set_locale" => {
                if let Some(code) = obj.get("locale").and_then(|v| v.as_str().ok()) {
                    self.engine.set_locale(parse_locale_code(code));
                }
                self.state_reply(None)
            }
            "toggle_filter" => match self.apply_toggle_filter() {
                Ok(()) => self.state_reply(None),
                Err(e) => self.state_reply(Some(&format!("{:?}", e))),
            },
            "undo" => {
                let _ = self.engine.undo();
                self.state_reply(None)
            }
            "redo" => {
                let _ = self.engine.redo();
                self.state_reply(None)
            }
            "dispatch_action" => {
                let act_res = match obj.get("action") {
                    Some(JsonValue::Str(raw_s)) => decode_editor_action_json(raw_s),
                    Some(val) => {
                        EditorAction::from_json(val).map_err(EngineError::InvalidActionPayload)
                    }
                    None => Err(EngineError::InvalidActionPayload(
                        "missing 'action' field".to_owned(),
                    )),
                };
                match act_res {
                    Ok(action) => {
                        self.last_action_json = encode_editor_action_json(&action);
                        if let EditorAction::SetActiveSelection {
                            sheet,
                            active_cell,
                            selection_rect,
                        } = &action
                        {
                            if sheet.0 as usize <= self.engine.sheet_count() {
                                self.active_sheet = *sheet;
                                self.active_cell = *active_cell;
                                self.selection_rect = *selection_rect;
                            }
                        }
                        match self.engine.dispatch_action(&action) {
                            Ok(_) => self.state_reply(None),
                            Err(e) => self.state_reply(Some(&format!("{:?}", e))),
                        }
                    }
                    Err(e) => self.state_reply(Some(&format!("{:?}", e))),
                }
            }
            "dispatch_batch" => {
                let batch_res = match obj.get("actions") {
                    Some(JsonValue::Str(raw_s)) => decode_action_batch_json(raw_s),
                    Some(val) => Vec::<EditorAction>::from_json(val)
                        .map_err(EngineError::InvalidActionPayload),
                    None => Err(EngineError::InvalidActionPayload(
                        "missing 'actions' field".to_owned(),
                    )),
                };
                match batch_res {
                    Ok(actions) => {
                        self.last_action_json = encode_action_batch_json(&actions);
                        match self.engine.dispatch_action_batch(&actions) {
                            Ok(_) => self.state_reply(None),
                            Err(e) => self.state_reply(Some(&format!("{:?}", e))),
                        }
                    }
                    Err(e) => self.state_reply(Some(&format!("{:?}", e))),
                }
            }
            "export_file" => {
                let fmt = obj
                    .get("format")
                    .and_then(|v| v.as_str().ok())
                    .unwrap_or("xlsx");
                let (bytes, filename, mime) = match fmt {
                    "ods" => (
                        self.engine.to_ods_bytes(),
                        "xlsx6_workbook.ods",
                        "application/vnd.oasis.opendocument.spreadsheet",
                    ),
                    "xls" => (
                        self.engine.to_biff8_xls_bytes(),
                        "xlsx6_workbook.xls",
                        "application/vnd.ms-excel",
                    ),
                    "csv_utf8" => match self.engine.export_sheet_csv_bytes(
                        self.active_sheet,
                        ',',
                        CsvEncoding::Utf8,
                    ) {
                        Ok(b) => (b, "xlsx6_sheet_utf8.csv", "text/csv;charset=utf-8"),
                        Err(e) => return self.error_reply(&format!("{:?}", e)),
                    },
                    "csv_cp949" => match self.engine.export_sheet_csv_bytes(
                        self.active_sheet,
                        ',',
                        CsvEncoding::Cp949,
                    ) {
                        Ok(b) => (b, "xlsx6_sheet_cp949.csv", "text/csv;charset=euc-kr"),
                        Err(e) => return self.error_reply(&format!("{:?}", e)),
                    },
                    "pdf" => match self.engine.export_sheet_vector_pdf(self.active_sheet, None) {
                        Ok(b) => (b, "xlsx6_sheet.pdf", "application/pdf"),
                        Err(e) => return self.error_reply(&format!("{:?}", e)),
                    },
                    _ => (
                        self.engine.to_xlsx_bytes(),
                        "xlsx6_workbook.xlsx",
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    ),
                };
                let len = bytes.len();
                WasmBridgeReply {
                    ok: true,
                    json: format!(
                        "{{\"ok\":true,\"export_format\":\"{}\",\"filename\":\"{}\",\"mime\":\"{}\",\"byte_len\":{}}}",
                        json_escape_str(fmt),
                        json_escape_str(filename),
                        json_escape_str(mime),
                        len
                    ),
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: bytes,
                }
            }
            "import_file" => {
                let fmt = obj
                    .get("format")
                    .and_then(|v| v.as_str().ok())
                    .unwrap_or("xlsx");
                let imported = match fmt {
                    "ods" => WorkbookEngine::from_ods_bytes(binary_in)
                        .map_err(|e| format!("ODS Fail-Closed: {:?}", e)),
                    "xls" => WorkbookEngine::from_biff8_xls_bytes(binary_in)
                        .map_err(|e| format!("BIFF8/OLE2 Fail-Closed: {:?}", e)),
                    "csv_cp949" => WorkbookEngine::from_csv_bytes(
                        "Imported_CP949",
                        binary_in,
                        ',',
                        Some(CsvEncoding::Cp949),
                    )
                    .map_err(|e| format!("CP949 CSV Fail-Closed: {:?}", e)),
                    "csv" | "csv_utf8" => WorkbookEngine::from_csv_bytes(
                        "Imported_CSV",
                        binary_in,
                        ',',
                        Some(CsvEncoding::Utf8),
                    )
                    .map_err(|e| format!("UTF-8 CSV Fail-Closed: {:?}", e)),
                    _ => WorkbookEngine::from_xlsx_bytes(binary_in)
                        .map_err(|e| format!("OOXML Fail-Closed: {:?}", e)),
                };
                match imported {
                    Ok(wb) => {
                        self.engine = wb;
                        self.active_sheet = SheetId(0);
                        self.active_cell = c_addr(1, 1);
                        self.selection_rect = CellRect::single(self.active_cell);
                        self.scroll_row = 0;
                        self.scroll_col = 0;
                        self.preset_id = format!("imported_{}", fmt);
                        self.filter_active = self
                            .engine
                            .auto_filter(SheetId(0))
                            .ok()
                            .and_then(|o| o)
                            .map(|a| !a.columns.is_empty())
                            .unwrap_or(false);
                        self.state_reply(None)
                    }
                    Err(err_msg) => self.state_reply(Some(&err_msg)),
                }
            }
            other => self.error_reply(&format!("unknown command '{}'", other)),
        }
    }

    fn error_reply(&self, msg: &str) -> WasmBridgeReply {
        WasmBridgeReply {
            ok: false,
            json: format!("{{\"ok\":false,\"error\":\"{}\"}}", json_escape_str(msg)),
            rgba_width: 0,
            rgba_height: 0,
            rgba: Vec::new(),
            binary: Vec::new(),
        }
    }

    fn state_reply(&mut self, non_fatal_error: Option<&str>) -> WasmBridgeReply {
        if (self.active_sheet.0 as usize) >= self.engine.sheet_count() {
            self.active_sheet = SheetId(0);
        }
        let (scene, fb) = match self.build_scene_and_rgba() {
            Ok(pair) => pair,
            Err(e) => return self.error_reply(&format!("render error: {:?}", e)),
        };

        let sid = self.active_sheet;
        let addr = self.active_cell;
        let active_locale = self.engine.locale();

        let val = self.engine.get_value(sid, addr);
        let value_kind = match val {
            CellValue::Blank => "Blank",
            CellValue::Number(_) => "Number",
            CellValue::Text(_) => "Text",
            CellValue::Bool(_) => "Bool",
            CellValue::Error(_) => "Error",
        };
        let display_text = self
            .engine
            .get_formatted_cell(sid, addr)
            .map(|fc| fc.text)
            .unwrap_or_default();

        let canon_a1 = self
            .engine
            .formula_text_canonical_a1(sid, addr)
            .ok()
            .flatten();
        let r1c1 = self.engine.formula_text_r1c1(sid, addr).ok().flatten();
        let ooxml_xlfn = self
            .engine
            .formula_text_ooxml_xlfn(sid, addr)
            .ok()
            .flatten();
        let active_loc_formula = self
            .engine
            .formula_text_localized(sid, addr, active_locale)
            .ok()
            .flatten();

        let raw_input = match active_loc_formula.as_deref() {
            Some(f) => f.to_owned(),
            None => match &val {
                CellValue::Blank => String::new(),
                CellValue::Number(n) => format!("{}", n),
                CellValue::Text(s) => s.clone(),
                CellValue::Bool(b) => {
                    if *b {
                        "TRUE".to_owned()
                    } else {
                        "FALSE".to_owned()
                    }
                }
                CellValue::Error(e) => e.as_excel_str().to_owned(),
            },
        };

        let f_en = self
            .engine
            .formula_text_localized(sid, addr, GridLocaleId::EnUs)
            .ok()
            .flatten();
        let f_ko = self
            .engine
            .formula_text_localized(sid, addr, GridLocaleId::KoKr)
            .ok()
            .flatten();
        let f_ja = self
            .engine
            .formula_text_localized(sid, addr, GridLocaleId::JaJp)
            .ok()
            .flatten();
        let f_de = self
            .engine
            .formula_text_localized(sid, addr, GridLocaleId::DeDe)
            .ok()
            .flatten();
        let f_fr = self
            .engine
            .formula_text_localized(sid, addr, GridLocaleId::FrFr)
            .ok()
            .flatten();
        let f_es = self
            .engine
            .formula_text_localized(sid, addr, GridLocaleId::EsEs)
            .ok()
            .flatten();

        let st = self.engine.cell_style(sid, addr).unwrap_or_default();
        let h_align_str = match st.h_align {
            HAlign::Left => "left",
            HAlign::Center => "center",
            HAlign::Right => "right",
            _ => "general",
        };
        let theme = &self.engine.styles().theme;
        let bg_hex = match &st.fill {
            FillSpec::Solid(c) => c.resolve_argb(theme).map(argb_to_rgb_hex),
            _ => None,
        };
        let fg_hex = st.font.color.resolve_argb(theme).map(argb_to_rgb_hex);
        let note_txt = self
            .engine
            .cell_note(sid, addr)
            .ok()
            .flatten()
            .map(|n| format!("{}: {}", n.author, n.text));

        let qstats = self.engine.last_query_stats();
        let sheet_names: Vec<String> = self
            .engine
            .sheet_names()
            .into_iter()
            .map(|s| s.to_owned())
            .collect();

        let mut j = String::with_capacity(24576);
        let ok_flag = non_fatal_error.is_none();
        let _ = write!(
            j,
            "{{\"ok\":{},\"error\":",
            if ok_flag { "true" } else { "false" }
        );
        write_opt_json_str(&mut j, non_fatal_error);
        let _ = write!(
            j,
            ",\"preset_id\":\"{}\",\"locale\":\"{}\",\"sheet_idx\":{},\"sheet_names\":[",
            json_escape_str(&self.preset_id),
            locale_to_code(active_locale),
            self.active_sheet.0
        );
        for (i, sn) in sheet_names.iter().enumerate() {
            if i > 0 {
                j.push(',');
            }
            let _ = write!(j, "\"{}\"", json_escape_str(sn));
        }
        let _ = write!(
            j,
            "],\"active_cell\":\"{}\",\"selection_range\":\"{}\",\"dpi_scale\":{},\"show_formulas\":{},\"show_gridlines\":{},\"show_headers\":{},\"filter_active\":{},\"can_undo\":{},\"can_redo\":{},\"undo_depth\":{},\"redo_depth\":{},",
            self.active_cell.to_a1(),
            self.selection_rect.to_a1_range(),
            self.dpi_scale,
            self.show_formulas,
            self.show_gridlines,
            self.show_headers,
            self.filter_active,
            self.engine.can_undo(),
            self.engine.can_redo(),
            self.engine.undo_depth(),
            self.engine.redo_depth()
        );

        j.push_str("\"cell_info\":{");
        let _ = write!(
            j,
            "\"raw_input\":\"{}\",\"display_text\":\"{}\",\"value_kind\":\"{}\",\"canonical_a1\":",
            json_escape_str(&raw_input),
            json_escape_str(&display_text),
            value_kind
        );
        write_opt_json_str(&mut j, canon_a1.as_deref());
        j.push_str(",\"r1c1\":");
        write_opt_json_str(&mut j, r1c1.as_deref());
        j.push_str(",\"ooxml_xlfn\":");
        write_opt_json_str(&mut j, ooxml_xlfn.as_deref());
        j.push_str(",\"locales\":{\"en-US\":");
        write_opt_json_str(&mut j, f_en.as_deref());
        j.push_str(",\"ko-KR\":");
        write_opt_json_str(&mut j, f_ko.as_deref());
        j.push_str(",\"ja-JP\":");
        write_opt_json_str(&mut j, f_ja.as_deref());
        j.push_str(",\"de-DE\":");
        write_opt_json_str(&mut j, f_de.as_deref());
        j.push_str(",\"fr-FR\":");
        write_opt_json_str(&mut j, f_fr.as_deref());
        j.push_str(",\"es-ES\":");
        write_opt_json_str(&mut j, f_es.as_deref());
        j.push_str("},\"note\":");
        write_opt_json_str(&mut j, note_txt.as_deref());
        let _ = write!(
            j,
            ",\"bold\":{},\"italic\":{},\"underline\":{},\"h_align\":\"{}\",\"num_fmt\":",
            st.font.bold, st.font.italic, st.font.underline, h_align_str
        );
        write_opt_json_str(&mut j, st.num_fmt.as_deref());
        j.push_str(",\"bg_hex\":");
        write_opt_json_str(&mut j, bg_hex.as_deref());
        j.push_str(",\"fg_hex\":");
        write_opt_json_str(&mut j, fg_hex.as_deref());
        j.push_str("},");

        let _ = write!(
            j,
            "\"engine_stats\":{{\"fn_catalog_count\":{},\"action_variants\":121,\"cse_hits\":{},\"zone_fast_hits\":{}}},\"last_action_json\":\"{}\",\"scene\":",
            EXCEL_FN_CATALOG.len(),
            qstats.cse_hits,
            qstats.zone_stripes_fast,
            json_escape_str(&self.last_action_json)
        );
        j.push_str(&scene.to_json());
        j.push('}');

        WasmBridgeReply {
            ok: ok_flag,
            json: j,
            rgba_width: fb.width,
            rgba_height: fb.height,
            rgba: fb.pixels,
            binary: Vec::new(),
        }
    }
}
