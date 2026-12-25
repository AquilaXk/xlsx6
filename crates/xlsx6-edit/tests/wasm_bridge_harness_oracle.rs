#![forbid(unsafe_code)]

use xlsx6_edit::json_bridge::JsonValue;
use xlsx6_edit::WasmDemoSession;

#[test]
fn wasm_demo_session_json_bridge_presets_and_multiformat_roundtrip() {
    let mut sess = WasmDemoSession::default();

    // 1. Initial KPI preset state + 8-layer RGBA framebuffer
    let init = sess.execute_json_command(r#"{"cmd":"init","clock_ms":1766577600000}"#, &[]);
    assert!(init.ok, "init failed: {}", init.json);
    assert!(init.rgba_width > 200 && init.rgba_height > 100);
    assert_eq!(
        init.rgba.len(),
        (init.rgba_width * init.rgba_height * 4) as usize
    );
    let parsed = JsonValue::parse(&init.json).unwrap();
    let obj = parsed.as_obj().unwrap();
    assert_eq!(
        obj.get("preset_id").unwrap().as_str().unwrap(),
        "revenue_kpi"
    );

    // 2. Dispatch real EditorAction JSON (`SetUserInput`) and verify live formula recalculation + Undo/Redo
    let edit_reply = sess.execute_json_command(
        r#"{"cmd":"dispatch_action","action":{"type":"SetUserInput","sheet":0,"addr":"B2","raw_input":"2000"}}"#,
        &[],
    );
    assert!(edit_reply.ok);
    let sel_d2 = sess.execute_json_command(r#"{"cmd":"select","addr":"D2"}"#, &[]);
    assert!(sel_d2.ok);
    assert!(
        sel_d2.json.contains("\"display_text\":\"3,680\""),
        "expected D2=3,680 after B2=2000, got {}",
        sel_d2.json
    );
    assert!(sel_d2.json.contains("\"de-DE\":\"=SUMME(B2:C2)\""));
    assert!(sel_d2.json.contains("\"fr-FR\":\"=SOMME(B2:C2)\""));
    assert!(sel_d2.json.contains("\"es-ES\":\"=SUMA(B2:C2)\""));

    let undo_rep = sess.execute_json_command(r#"{"cmd":"undo"}"#, &[]);
    assert!(undo_rep.ok);
    assert!(undo_rep.json.contains("\"display_text\":\"3,100\""));
    let redo_rep = sess.execute_json_command(r#"{"cmd":"redo"}"#, &[]);
    assert!(redo_rep.ok);
    assert!(redo_rep.json.contains("\"display_text\":\"3,680\""));

    // 3. Switch to 2x Retina DPI scale and check doubled pixel dimensions
    let retina = sess.execute_json_command(r#"{"cmd":"set_view","dpi_scale":2}"#, &[]);
    assert!(retina.ok);
    assert_eq!(retina.rgba_width, init.rgba_width * 2);
    assert_eq!(retina.rgba_height, init.rgba_height * 2);

    // 4. AutoFilter preset + filter toggle recalculating SUBTOTAL(109, ...)
    let af_init =
        sess.execute_json_command(r#"{"cmd":"load_preset","preset":"autofilter_ops"}"#, &[]);
    assert!(af_init.ok);
    let af_toggled = sess.execute_json_command(r#"{"cmd":"toggle_filter"}"#, &[]);
    assert!(af_toggled.ok);
    assert!(af_toggled.json.contains("\"filter_active\":false"));

    // 5. Quant ETS + Bond + Dynamic Array Spill preset
    let quant = sess.execute_json_command(r#"{"cmd":"load_preset","preset":"finance_ets"}"#, &[]);
    assert!(quant.ok);
    assert!(quant.json.contains("FORECAST.ETS"));

    // 6. Multi-format binary export & import roundtrip (XLSX, ODS, XLS, CSV CP949, PDF)
    for fmt in ["xlsx", "ods", "xls", "csv_utf8", "csv_cp949", "pdf"] {
        let exp = sess.execute_json_command(
            &format!(r#"{{"cmd":"export_file","format":"{}"}}"#, fmt),
            &[],
        );
        assert!(exp.ok, "export {} failed: {}", fmt, exp.json);
        assert!(!exp.binary.is_empty(), "export {} empty bytes", fmt);
        if fmt != "pdf" {
            let imp = sess.execute_json_command(
                &format!(r#"{{"cmd":"import_file","format":"{}"}}"#, fmt),
                &exp.binary,
            );
            assert!(imp.ok, "import {} failed: {}", fmt, imp.json);
        }
    }
}
