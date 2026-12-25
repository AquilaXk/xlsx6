use std::fmt::Write as _;

use xlsx6::formula::fn_registry::EXCEL_FN_CATALOG;
use xlsx6::{
    argb_to_rgb_hex, decode_action_batch_json, decode_editor_action_json, encode_action_batch_json,
    encode_editor_action_json, plan_sheet_pages, rasterize_pixel_canvas_scene,
    set_wasm_host_unix_ms, AutoFilterSpec, CellAddr, CellRect, CellValue, CsvEncoding,
    DiscreteFilters, EditorAction, EngineError, FillSpec, FilterColumnPredicate, FilterColumnSpec,
    FontRegistry, GridLocaleId, HAlign, JsonCodec, JsonValue, PdfExportOptions, PixelCanvasConfig,
    PixelCanvasScene, RenderPageOptions, RgbaFrameBuffer, SheetId, WorkbookEngine,
    WorkbookFormatsExt, WorkbookRenderExt,
};

use crate::presets::{
    build_autofilter_ops_workbook, build_finance_ets_workbook, build_revenue_kpi_workbook, c_addr,
    c_rect,
};

/// Result payload returned by `WasmDemoSession::execute_json_command`.
#[derive(Debug, Clone)]
pub struct WasmBridgeReply {
    pub ok: bool,
    pub json: String,
    pub rgba_width: u32,
    pub rgba_height: u32,
    pub rgba: Vec<u8>,
    pub binary: Vec<u8>,
}

/// Interactive stateful spreadsheet session hosted inside `xlsx6-wasm`.
pub struct WasmDemoSession {
    pub engine: WorkbookEngine,
    pub fonts: FontRegistry,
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
    pub dirty: bool,
    pub revision: u64,
}

impl Default for WasmDemoSession {
    fn default() -> Self {
        Self::from_preset("revenue_kpi")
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

/// Converts a `GridLocaleId` into its canonical BCP-47 locale code string.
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

/// Parses a locale code string into a `GridLocaleId`, defaulting to `GridLocaleId::EnUs`.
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

impl WasmDemoSession {
    /// Creates a new session initialized with an empty single-sheet (`Sheet1`) workbook.
    pub fn blank() -> Self {
        let engine = WorkbookEngine::new("Sheet1");
        let init_cell = c_addr(1, 1);
        let init_action = EditorAction::SetActiveSelection {
            sheet: SheetId(0),
            active_cell: init_cell,
            selection_rect: CellRect::single(init_cell),
        };
        Self {
            engine,
            fonts: FontRegistry::new(),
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
            preset_id: "blank".to_owned(),
            filter_active: false,
            last_action_json: encode_editor_action_json(&init_action),
            dirty: false,
            revision: 0,
        }
    }

    /// Creates a new session populated from a named built-in workbook preset.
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
        Self {
            engine,
            fonts: FontRegistry::new(),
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
            last_action_json: encode_editor_action_json(&init_action),
            dirty: false,
            revision: 0,
        }
    }

    /// Returns the currently visible cell rectangle based on scroll offset and viewport dimensions.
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

    /// Builds a `PixelCanvasConfig` reflecting the session's active view, selection, and DPI settings.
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

    /// Builds the active sheet's pixel canvas scene and rasterizes it into an RGBA8 framebuffer.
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

    fn bump_revision(&mut self) {
        self.dirty = true;
        self.revision = self.revision.saturating_add(1);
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
        self.bump_revision();
        Ok(())
    }

    fn document_state_json(&self) -> String {
        format!(
            "{{\"ok\":true,\"dirty\":{},\"revision\":{},\"sheet_count\":{},\"active_sheet\":{},\"active_cell\":\"{}\",\"selection_range\":\"{}\",\"can_undo\":{},\"can_redo\":{},\"font_count\":{},\"fn_catalog_count\":{}}}",
            self.dirty,
            self.revision,
            self.engine.sheet_count(),
            self.active_sheet.0,
            self.active_cell.to_a1(),
            self.selection_rect.to_a1_range(),
            self.engine.can_undo(),
            self.engine.can_redo(),
            self.fonts.font_count(),
            EXCEL_FN_CATALOG.len()
        )
    }

    /// Executes a JSON RPC command with an optional binary payload and returns the bridge reply.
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
            "set_view" => {
                if let Some(d) = obj.get("dpi_scale").and_then(json_num) {
                    self.dpi_scale = (d.round() as u32).clamp(1, 2);
                }
                if let Some(v) = obj.get("show_formulas").and_then(|v| v.as_bool().ok()) {
                    self.show_formulas = v;
                }
                if let Some(v) = obj.get("show_gridlines").and_then(|v| v.as_bool().ok()) {
                    self.show_gridlines = v;
                }
                if let Some(v) = obj.get("show_headers").and_then(|v| v.as_bool().ok()) {
                    self.show_headers = v;
                }
                if let Some(v) = obj.get("scroll_row").and_then(json_num) {
                    self.scroll_row = v.max(0.0) as u32;
                }
                if let Some(v) = obj.get("scroll_col").and_then(json_num) {
                    self.scroll_col = v.max(0.0) as u16;
                }
                if let Some(v) = obj.get("viewport_rows").and_then(json_num) {
                    self.viewport_rows = (v.round() as u32).clamp(4, 200);
                }
                if let Some(v) = obj.get("viewport_cols").and_then(json_num) {
                    self.viewport_cols = (v.round() as u16).clamp(3, 64);
                }
                self.state_reply(None)
            }
            "create_blank" => {
                let keep_fonts = std::mem::take(&mut self.fonts);
                let keep_loc = self.engine.locale();
                *self = Self::blank();
                self.fonts = keep_fonts;
                self.engine.set_locale(keep_loc);
                self.state_reply(None)
            }
            "create_sample" => {
                let keep_fonts = std::mem::take(&mut self.fonts);
                let keep_loc = self.engine.locale();
                *self = Self::default();
                self.fonts = keep_fonts;
                self.engine.set_locale(keep_loc);
                self.engine.recalculate_all();
                self.state_reply(None)
            }
            "get_document_state" => WasmBridgeReply {
                ok: true,
                json: self.document_state_json(),
                rgba_width: 0,
                rgba_height: 0,
                rgba: Vec::new(),
                binary: Vec::new(),
            },
            "notify_saved" => {
                self.dirty = false;
                WasmBridgeReply {
                    ok: true,
                    json: self.document_state_json(),
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: Vec::new(),
                }
            }
            "recalculate" => {
                self.engine.recalculate_all();
                let st = self.engine.last_query_stats();
                WasmBridgeReply {
                    ok: true,
                    json: format!(
                        "{{\"ok\":true,\"formulas_evaluated\":{},\"cse_hits\":{},\"zone_stripes_fast\":{},\"hash_index_probes\":{}}}",
                        st.formulas_evaluated, st.cse_hits, st.zone_stripes_fast, st.hash_index_probes
                    ),
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: Vec::new(),
                }
            }
            "explain_plan" => {
                let plan = self.engine.explain_calc_plan();
                WasmBridgeReply {
                    ok: true,
                    json: plan.explain_json(),
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: Vec::new(),
                }
            }
            "read_paragraph_range" => {
                let sheet_idx = obj
                    .get("sheet")
                    .or_else(|| obj.get("sheetIdx"))
                    .and_then(json_num)
                    .map(|n| n.max(0.0) as u16)
                    .unwrap_or(self.active_sheet.0);
                let sid = SheetId(sheet_idx);
                let start = obj
                    .get("start")
                    .and_then(json_num)
                    .map(|n| n.max(0.0) as usize)
                    .unwrap_or(0);
                let count = obj
                    .get("count")
                    .and_then(json_num)
                    .map(|n| (n.max(1.0) as usize).min(500))
                    .unwrap_or(50);

                let Some(sh) = self.engine.sheet_ref(sid) else {
                    return self.error_reply(&format!("sheet index {} out of bounds", sheet_idx));
                };
                let sheet_name = sh.name.clone();
                let mut rows_data: Vec<(CellAddr, String, Option<String>)> = Vec::new();
                for (r, cols) in sh.iter_all_rows() {
                    for (c, cell) in cols {
                        if cell.is_spill_ghost {
                            continue;
                        }
                        if cell.value.is_blank() && cell.raw_formula.is_none() {
                            continue;
                        }
                        let addr = CellAddr { row: r, col: c };
                        let disp = self
                            .engine
                            .get_formatted_cell(sid, addr)
                            .map(|fc| fc.text)
                            .unwrap_or_default();
                        rows_data.push((addr, disp, cell.raw_formula.clone()));
                    }
                }
                let total = rows_data.len();
                let end = start.saturating_add(count).min(total);
                let slice = if start < total {
                    &rows_data[start..end]
                } else {
                    &[]
                };
                let mut j = String::with_capacity(slice.len() * 96 + 128);
                let _ = write!(
                    j,
                    "{{\"ok\":true,\"sheet\":{},\"sheet_name\":\"{}\",\"start\":{},\"count\":{},\"total\":{},\"paragraphs\":[",
                    sheet_idx,
                    json_escape_str(&sheet_name),
                    start,
                    slice.len(),
                    total
                );
                for (offset, (addr, disp, fml)) in slice.iter().enumerate() {
                    if offset > 0 {
                        j.push(',');
                    }
                    let idx = start + offset;
                    let _ = write!(
                        j,
                        "{{\"index\":{},\"addr\":\"{}\",\"row\":{},\"col\":{},\"text\":\"{}\",\"formula\":",
                        idx,
                        addr.to_a1(),
                        addr.row,
                        addr.col,
                        json_escape_str(disp)
                    );
                    write_opt_json_str(&mut j, fml.as_deref());
                    j.push('}');
                }
                j.push_str("]}");
                WasmBridgeReply {
                    ok: true,
                    json: j,
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: Vec::new(),
                }
            }
            "apply_copilot_edits" => {
                let edits_arr = match obj.get("edits") {
                    Some(JsonValue::Array(arr)) => arr,
                    _ => return self.error_reply("apply_copilot_edits requires an 'edits' array"),
                };
                let mut actions: Vec<EditorAction> = Vec::with_capacity(edits_arr.len());
                for item in edits_arr {
                    let Ok(eobj) = item.as_obj() else {
                        return self.error_reply("each copilot edit must be an object");
                    };
                    let sheet_idx = eobj
                        .get("sheet")
                        .or_else(|| eobj.get("sheetIdx"))
                        .and_then(json_num)
                        .map(|n| n.max(0.0) as u16)
                        .unwrap_or(self.active_sheet.0);
                    let sid = SheetId(sheet_idx);
                    let addr = if let Some(a1) = eobj.get("addr").and_then(|v| v.as_str().ok()) {
                        match CellAddr::from_a1(a1) {
                            Ok(a) => a,
                            Err(e) => {
                                return self.error_reply(&format!("invalid addr '{}': {}", a1, e))
                            }
                        }
                    } else if let (Some(r), Some(c)) = (
                        eobj.get("row").and_then(json_num),
                        eobj.get("col").and_then(json_num),
                    ) {
                        match CellAddr::new(r.max(1.0) as u32, c.max(1.0) as u16) {
                            Ok(a) => a,
                            Err(e) => return self.error_reply(&format!("invalid row/col: {}", e)),
                        }
                    } else {
                        self.active_cell
                    };

                    let raw_input_opt: Option<String> = eobj
                        .get("raw_input")
                        .or_else(|| eobj.get("formula"))
                        .or_else(|| eobj.get("text"))
                        .and_then(|v| v.as_str().ok())
                        .map(str::to_owned)
                        .or_else(|| match eobj.get("value") {
                            Some(JsonValue::Str(s)) => Some(s.clone()),
                            Some(JsonValue::Number(n)) => Some(n.to_string()),
                            Some(JsonValue::Bool(b)) => {
                                Some(if *b { "TRUE" } else { "FALSE" }.to_owned())
                            }
                            Some(JsonValue::Null) => Some(String::new()),
                            _ => None,
                        });

                    let Some(raw_input) = raw_input_opt else {
                        return self
                            .error_reply("copilot edit missing raw_input/text/formula/value");
                    };
                    if raw_input.is_empty() {
                        actions.push(EditorAction::ClearCell { sheet: sid, addr });
                    } else {
                        actions.push(EditorAction::SetUserInput {
                            sheet: sid,
                            addr,
                            raw_input,
                        });
                    }
                }
                let applied = actions.len();
                for act in &actions {
                    if let Err(e) = self.engine.dispatch_action(act) {
                        return self.error_reply(&format!("apply_copilot_edits failed: {}", e));
                    }
                }
                self.engine.recalculate_all();
                if applied > 0 {
                    self.dirty = true;
                    self.revision = self.revision.saturating_add(1);
                }
                let state_reply = self.state_reply(None);
                WasmBridgeReply {
                    ok: true,
                    json: format!(
                        "{{\"ok\":true,\"applied\":{},\"revision\":{},\"dirty\":{},\"state\":{}}}",
                        applied, self.revision, self.dirty, state_reply.json
                    ),
                    rgba_width: state_reply.rgba_width,
                    rgba_height: state_reply.rgba_height,
                    rgba: state_reply.rgba,
                    binary: Vec::new(),
                }
            }
            "get_caret_rect" => {
                let (scene, _) = match self.build_scene_and_rgba() {
                    Ok(pair) => pair,
                    Err(e) => return self.error_reply(&format!("{:?}", e)),
                };
                let (x, y, w, h) = scene
                    .cells
                    .iter()
                    .find(|c| c.row == self.active_cell.row && c.col == self.active_cell.col)
                    .map(|c| (c.x, c.y, c.width, c.height))
                    .unwrap_or((scene.origin_x, scene.origin_y, 64, 20));
                WasmBridgeReply {
                    ok: true,
                    json: format!(
                        "{{\"ok\":true,\"cell\":\"{}\",\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
                        self.active_cell.to_a1(),
                        x,
                        y,
                        w,
                        h
                    ),
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: Vec::new(),
                }
            }
            "get_print_pages" => {
                let dpi = obj
                    .get("dpi")
                    .and_then(json_num)
                    .unwrap_or(96.0)
                    .clamp(36.0, 300.0);
                let gridlines = obj.get("gridlines").and_then(|v| v.as_bool().ok());
                let no_hf = obj
                    .get("no_hf")
                    .and_then(|v| v.as_bool().ok())
                    .unwrap_or(true);
                let opts = RenderPageOptions {
                    dpi,
                    print_gridlines: gridlines.or(Some(false)),
                    calc_default_header_footer: !no_hf,
                    ..RenderPageOptions::default()
                };
                let pt_to_px = dpi / 72.0;
                let mut j = String::from("{\"ok\":true,\"dpi\":");
                let _ = write!(j, "{},\"pages\":[", dpi);
                let mut first = true;
                for si in 0..self.engine.sheet_count() {
                    let sid = SheetId(si as u16);
                    if let Some(sh) = self.engine.sheet_ref(sid) {
                        if sh.visibility != xlsx6::SheetVisibility::Visible {
                            continue;
                        }
                    }
                    if let Ok(tiles) = plan_sheet_pages(&self.engine, sid, &opts) {
                        for t in tiles {
                            if !first {
                                j.push(',');
                            }
                            first = false;
                            let w_px = (t.page_width_pt * pt_to_px).round().max(16.0) as u32;
                            let h_px = (t.page_height_pt * pt_to_px).round().max(16.0) as u32;
                            let _ = write!(
                                j,
                                "{{\"sheet_idx\":{},\"sheet_name\":\"{}\",\"page_index\":{},\"width_pt\":{:.2},\"height_pt\":{:.2},\"width_px\":{},\"height_px\":{},\"scale\":{:.4}}}",
                                si,
                                json_escape_str(&t.sheet_name),
                                t.page_index_in_sheet,
                                t.page_width_pt,
                                t.page_height_pt,
                                w_px,
                                h_px,
                                t.scale
                            );
                        }
                    }
                }
                j.push_str("]}");
                WasmBridgeReply {
                    ok: true,
                    json: j,
                    rgba_width: 0,
                    rgba_height: 0,
                    rgba: Vec::new(),
                    binary: Vec::new(),
                }
            }
            "verify_bytes" => {
                let fmt = obj
                    .get("format")
                    .and_then(|v| v.as_str().ok())
                    .unwrap_or("xlsx");
                let res = match fmt {
                    "ods" => WorkbookEngine::from_ods_bytes(binary_in).map_err(|e| format!("{e}")),
                    "xls" => {
                        WorkbookEngine::from_biff8_xls_bytes(binary_in).map_err(|e| format!("{e}"))
                    }
                    "csv_cp949" => WorkbookEngine::from_csv_bytes(
                        "Verify",
                        binary_in,
                        ',',
                        Some(CsvEncoding::Cp949),
                    )
                    .map_err(|e| format!("{e}")),
                    "csv" | "csv_utf8" => WorkbookEngine::from_csv_bytes(
                        "Verify",
                        binary_in,
                        ',',
                        Some(CsvEncoding::Utf8),
                    )
                    .map_err(|e| format!("{e}")),
                    _ => WorkbookEngine::from_xlsx_bytes(binary_in).map_err(|e| format!("{e}")),
                };
                match res {
                    Ok(wb) => {
                        let mut cell_count = 0usize;
                        for si in 0..wb.sheet_count() {
                            if let Some(sh) = wb.sheet_ref(SheetId(si as u16)) {
                                cell_count += sh.populated_count();
                            }
                        }
                        WasmBridgeReply {
                            ok: true,
                            json: format!(
                                "{{\"ok\":true,\"valid\":true,\"format\":\"{}\",\"sheet_count\":{},\"cell_count\":{}}}",
                                json_escape_str(fmt),
                                wb.sheet_count(),
                                cell_count
                            ),
                            rgba_width: 0,
                            rgba_height: 0,
                            rgba: Vec::new(),
                            binary: Vec::new(),
                        }
                    }
                    Err(msg) => WasmBridgeReply {
                        ok: true,
                        json: format!(
                            "{{\"ok\":true,\"valid\":false,\"format\":\"{}\",\"error\":\"{}\"}}",
                            json_escape_str(fmt),
                            json_escape_str(&msg)
                        ),
                        rgba_width: 0,
                        rgba_height: 0,
                        rgba: Vec::new(),
                        binary: Vec::new(),
                    },
                }
            }
            "load_preset" => {
                let preset = obj
                    .get("preset")
                    .and_then(|v| v.as_str().ok())
                    .unwrap_or("revenue_kpi");
                let keep_dpi = self.dpi_scale;
                let keep_loc = self.engine.locale();
                let keep_fonts = std::mem::take(&mut self.fonts);
                *self = Self::from_preset(preset);
                self.dpi_scale = keep_dpi;
                self.fonts = keep_fonts;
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
                self.bump_revision();
                self.state_reply(None)
            }
            "redo" => {
                let _ = self.engine.redo();
                self.bump_revision();
                self.state_reply(None)
            }
            "dispatch_action" => {
                let act_res = match obj.get("action") {
                    Some(JsonValue::Str(raw_s)) => decode_editor_action_json(raw_s),
                    Some(val) => EditorAction::from_json(val)
                        .map_err(|e| EngineError::InvalidActionPayload(e.to_string())),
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
                            Ok(_) => {
                                self.bump_revision();
                                self.state_reply(None)
                            }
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
                        .map_err(|e| EngineError::InvalidActionPayload(e.to_string())),
                    None => Err(EngineError::InvalidActionPayload(
                        "missing 'actions' field".to_owned(),
                    )),
                };
                match batch_res {
                    Ok(actions) => {
                        self.last_action_json = encode_action_batch_json(&actions);
                        match self.engine.dispatch_action_batch(&actions) {
                            Ok(_) => {
                                self.bump_revision();
                                self.state_reply(None)
                            }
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
                    "pdf" => match self.engine.export_workbook_pdf_with_options(
                        &mut self.fonts,
                        &PdfExportOptions::default(),
                    ) {
                        Ok(b) => (b, "xlsx6_workbook.pdf", "application/pdf"),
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
                    Ok(mut wb) => {
                        wb.recalculate_all();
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
                        self.dirty = false;
                        self.revision = self.revision.saturating_add(1);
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
            ",\"preset_id\":\"{}\",\"locale\":\"{}\",\"dirty\":{},\"revision\":{},\"sheet_idx\":{},\"sheet_names\":[",
            json_escape_str(&self.preset_id),
            locale_to_code(active_locale),
            self.dirty,
            self.revision,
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
            "],\"active_cell\":\"{}\",\"selection_range\":\"{}\",\"dpi_scale\":{},\"show_formulas\":{},\"show_gridlines\":{},\"show_headers\":{},\"filter_active\":{},\"can_undo\":{},\"can_redo\":{},\"undo_depth\":{},\"redo_depth\":{},\"font_count\":{},",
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
            self.engine.redo_depth(),
            self.fonts.font_count()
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
