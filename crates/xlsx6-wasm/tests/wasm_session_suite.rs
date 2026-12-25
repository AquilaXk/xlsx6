#![forbid(unsafe_code)]

//! Comprehensive native test suite for `xlsx6-wasm` session bridge & host office shell RPC handlers.

use xlsx6_wasm::WasmDemoSession;

#[test]
fn preset_revenue_kpi_initializes_and_renders_rgba() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let reply = sess.execute_json_command(r#"{"cmd":"state"}"#, &[]);
    assert!(reply.ok);
    assert!(reply.rgba_width > 100 && reply.rgba_height > 80);
    assert_eq!(
        reply.rgba.len(),
        (reply.rgba_width as usize) * (reply.rgba_height as usize) * 4
    );
}

#[test]
fn preset_autofilter_ops_and_finance_ets_initialize_cleanly() {
    for preset in ["autofilter_ops", "finance_ets"] {
        let mut sess = WasmDemoSession::from_preset(preset);
        let reply = sess.execute_json_command(r#"{"cmd":"get_document_state"}"#, &[]);
        assert!(reply.ok, "preset {preset} must succeed");
        assert!(reply.json.contains("\"ok\":true"));
    }
}

#[test]
fn create_blank_and_notify_saved_track_dirty_and_revision() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let blank = sess.execute_json_command(r#"{"cmd":"create_blank","sheet_name":"Clean"}"#, &[]);
    assert!(blank.ok);

    let edit = sess.execute_json_command(
        r#"{"cmd":"apply_copilot_edits","edits":[{"addr":"A1","raw_input":"Revenue"},{"addr":"B1","raw_input":"=100+25"}]}"#,
        &[],
    );
    assert!(edit.ok);
    assert!(edit.json.contains("\"applied\":2"));
    assert!(edit.json.contains("\"dirty\":true"));

    let saved = sess.execute_json_command(r#"{"cmd":"notify_saved"}"#, &[]);
    assert!(saved.ok);
    let st = sess.execute_json_command(r#"{"cmd":"get_document_state"}"#, &[]);
    assert!(st.json.contains("\"dirty\":false"));
}

#[test]
fn read_paragraph_range_returns_structured_rows_and_computed_values() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let rep = sess.execute_json_command(
        r#"{"cmd":"read_paragraph_range","sheet":0,"start_row":1,"end_row":5,"start_col":1,"end_col":4}"#,
        &[],
    );
    assert!(rep.ok, "read_paragraph_range failed: {}", rep.json);
    assert!(rep.json.contains("\"ok\":true"));
    assert!(rep.json.contains("\"paragraphs\""));
}

#[test]
fn read_paragraph_range_supports_a1_range_and_rejects_invalid_sheet() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let rep = sess.execute_json_command(r#"{"cmd":"read_paragraph_range","range":"A1:D4"}"#, &[]);
    assert!(rep.ok, "A1 range failed: {}", rep.json);

    let bad = sess.execute_json_command(
        r#"{"cmd":"read_paragraph_range","sheet":99,"start_row":1,"end_row":3}"#,
        &[],
    );
    assert!(!bad.ok, "out-of-bounds sheet must fail closed");
}

#[test]
fn apply_copilot_edits_sets_values_formulas_and_clears_cells() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let r1 = sess.execute_json_command(
        r#"{"cmd":"apply_copilot_edits","edits":[{"addr":"A10","text":"Bonus"},{"addr":"B10","value":500},{"addr":"C10","formula":"=B10*2"}]}"#,
        &[],
    );
    assert!(r1.ok, "apply_copilot_edits failed: {}", r1.json);
    assert!(r1.json.contains("\"applied\":3"));

    let read = sess.execute_json_command(
        r#"{"cmd":"read_paragraph_range","sheet":0,"start":0,"count":200}"#,
        &[],
    );
    assert!(read.ok);
    assert!(read.json.contains("Bonus"));
    assert!(read.json.contains("1000") || read.json.contains("1,000"));

    // Clear cell via empty string / null
    let clear = sess.execute_json_command(
        r#"{"cmd":"apply_copilot_edits","edits":[{"addr":"A10","value":null}]}"#,
        &[],
    );
    assert!(clear.ok, "clear cell failed: {}", clear.json);
    assert!(clear.json.contains("\"applied\":1"));
}

#[test]
fn apply_copilot_edits_rejects_invalid_payloads_fail_closed() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    assert!(
        !sess
            .execute_json_command(r#"{"cmd":"apply_copilot_edits"}"#, &[])
            .ok
    );
    assert!(
        !sess
            .execute_json_command(
                r#"{"cmd":"apply_copilot_edits","edits":[{"addr":"NOT_A_CELL","text":"x"}]}"#,
                &[],
            )
            .ok
    );
    assert!(
        !sess
            .execute_json_command(
                r#"{"cmd":"apply_copilot_edits","edits":[{"addr":"A1"}]}"#,
                &[],
            )
            .ok
    );
}

#[test]
fn undo_and_redo_revert_and_restore_copilot_edits() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let _ = sess.execute_json_command(
        r#"{"cmd":"apply_copilot_edits","edits":[{"addr":"A12","text":"UndoMe"}]}"#,
        &[],
    );
    let undo = sess.execute_json_command(r#"{"cmd":"undo"}"#, &[]);
    assert!(undo.ok);
    let after_undo =
        sess.execute_json_command(r#"{"cmd":"read_paragraph_range","range":"A12:A12"}"#, &[]);
    assert!(!after_undo.json.contains("UndoMe"));

    let redo = sess.execute_json_command(r#"{"cmd":"redo"}"#, &[]);
    assert!(redo.ok);
    let after_redo =
        sess.execute_json_command(r#"{"cmd":"read_paragraph_range","range":"A12:A12"}"#, &[]);
    assert!(after_redo.json.contains("UndoMe"));
}

#[test]
fn set_view_and_select_update_viewport_and_caret_rect() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let view = sess.execute_json_command(
        r#"{"cmd":"set_view","dpi_scale":2,"show_formulas":true,"show_gridlines":false,"show_headers":true,"viewport_rows":12,"viewport_cols":8}"#,
        &[],
    );
    assert!(view.ok);
    assert!(view.rgba_width > 200);

    let sel = sess.execute_json_command(r#"{"cmd":"select","addr":"C3","range":"C3:D5"}"#, &[]);
    assert!(sel.ok);

    let caret = sess.execute_json_command(r#"{"cmd":"get_caret_rect"}"#, &[]);
    assert!(caret.ok);
    assert!(caret.json.contains("\"width\"") && caret.json.contains("\"height\""));
}

#[test]
fn recalculate_and_explain_plan_succeed() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let recalc = sess.execute_json_command(r#"{"cmd":"recalculate"}"#, &[]);
    assert!(recalc.ok);

    let plan = sess.execute_json_command(r#"{"cmd":"explain_plan"}"#, &[]);
    assert!(plan.ok);
    assert!(plan.json.starts_with('{') && plan.json.contains("formulas"));
}

#[test]
fn toggle_filter_and_set_locale_work_without_error() {
    let mut sess = WasmDemoSession::from_preset("autofilter_ops");
    let f1 = sess.execute_json_command(r#"{"cmd":"toggle_filter"}"#, &[]);
    assert!(f1.ok);
    let f2 = sess.execute_json_command(r#"{"cmd":"toggle_filter"}"#, &[]);
    assert!(f2.ok);

    let loc = sess.execute_json_command(r#"{"cmd":"set_locale","locale":"de-DE"}"#, &[]);
    assert!(loc.ok);
}

#[test]
fn export_and_import_xlsx_ods_xls_pdf_roundtrip() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");

    for fmt in ["xlsx", "ods", "xls"] {
        let exp =
            sess.execute_json_command(&format!(r#"{{"cmd":"export_file","format":"{fmt}"}}"#), &[]);
        assert!(exp.ok, "export {fmt} failed: {}", exp.json);
        assert!(!exp.binary.is_empty(), "export {fmt} produced empty bytes");

        let ver = sess.execute_json_command(
            &format!(r#"{{"cmd":"verify_bytes","format":"{fmt}"}}"#),
            &exp.binary,
        );
        assert!(ver.ok, "verify {fmt} failed: {}", ver.json);

        let imp = sess.execute_json_command(
            &format!(r#"{{"cmd":"import_file","format":"{fmt}"}}"#),
            &exp.binary,
        );
        assert!(imp.ok, "import {fmt} failed: {}", imp.json);
    }

    let pdf = sess.execute_json_command(r#"{"cmd":"export_file","format":"pdf"}"#, &[]);
    assert!(pdf.ok, "export pdf failed: {}", pdf.json);
    assert!(pdf.binary.starts_with(b"%PDF-1.7"));
}

#[test]
fn get_print_pages_returns_valid_page_metadata() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let pages = sess.execute_json_command(r#"{"cmd":"get_print_pages"}"#, &[]);
    assert!(pages.ok, "get_print_pages failed: {}", pages.json);
    assert!(pages.json.contains("\"pages\":[") && pages.json.contains("\"width_px\""));
}

#[test]
fn load_preset_switches_active_workbook() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let sw = sess.execute_json_command(r#"{"cmd":"load_preset","preset":"finance_ets"}"#, &[]);
    assert!(sw.ok);
    assert!(sw.json.contains("finance_ets"));
}

#[test]
fn invalid_json_and_non_object_command_fail_closed() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    assert!(!sess.execute_json_command("{not valid json", &[]).ok);
    assert!(!sess.execute_json_command("[1,2,3]", &[]).ok);
}

#[test]
fn verify_bytes_rejects_corrupt_binary_fail_closed() {
    let mut sess = WasmDemoSession::from_preset("revenue_kpi");
    let bad = sess.execute_json_command(r#"{"cmd":"verify_bytes","format":"xlsx"}"#, b"corrupt");
    assert!(!bad.ok || bad.json.contains("\"valid\":false"));
}
