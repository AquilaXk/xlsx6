#![forbid(unsafe_code)]

use xlsx6_edit::WorkbookEngine;
use xlsx6_grid::{
    color_from_1_to_56, parse_color_bracket_token, CellAddr, CellValue, GridLocaleId, HAlign, Style,
};

fn build_cleanroom_64_color_workbook_bytes() -> Vec<u8> {
    let mut wb = WorkbookEngine::new("Colors");
    let named = [
        "Black", "White", "Red", "Green", "Blue", "Yellow", "Magenta", "Cyan",
    ];
    let mut labels: Vec<String> = named.iter().map(|s| (*s).to_owned()).collect();
    for idx in 1..=56u8 {
        labels.push(format!("Color{}", idx));
    }
    let pair_cols: [(u16, u16); 4] = [(1, 2), (4, 5), (7, 8), (10, 11)];
    for (i, label) in labels.iter().enumerate() {
        let row = (i / 4) as u32 + 1;
        let (lc, vc) = pair_cols[i % 4];
        let la = CellAddr::new(row, lc).unwrap().to_a1();
        let va = CellAddr::new(row, vc).unwrap().to_a1();
        let st = Style::new().num_fmt(format!("[{}]0", label));
        wb.sheet_mut("Colors")
            .unwrap()
            .put(la.as_str(), label.as_str())
            .unwrap()
            .put_styled(va.as_str(), 888888.0, &st)
            .unwrap();
    }
    wb.to_xlsx_bytes()
}

#[test]
fn reference_number_format_colors_xlsx_matches_all_64_cells_and_roundtrips() {
    let bytes = build_cleanroom_64_color_workbook_bytes();
    let wb = WorkbookEngine::from_xlsx_bytes(&bytes).unwrap();

    let pair_cols: [(u16, u16); 4] = [(1, 2), (4, 5), (7, 8), (10, 11)];
    let mut verified_pairs = 0usize;
    let mut seen_named = 0usize;
    let mut seen_indexed = [false; 57];

    for row in 1..=16u32 {
        for &(label_col, val_col) in &pair_cols {
            let label_addr = CellAddr::new(row, label_col).unwrap();
            let val_addr = CellAddr::new(row, val_col).unwrap();
            let label_val = wb.get(0usize, label_addr).unwrap();
            let label_str = match label_val {
                CellValue::Text(s) if !s.trim().is_empty() => s,
                _ => continue,
            };

            let expected_color = parse_color_bracket_token(&label_str).unwrap();
            let formatted = wb.get_formatted_cell(0usize, val_addr).unwrap();
            assert_eq!(formatted.text, "888888");
            assert_eq!(formatted.color, Some(expected_color.argb));
            assert_eq!(
                formatted.color_index_1_to_56,
                Some(expected_color.color_index_1_to_56)
            );
            assert_eq!(formatted.align_hint, HAlign::Right);

            if label_str.starts_with("Color") {
                seen_indexed[expected_color.color_index_1_to_56 as usize] = true;
            } else {
                seen_named += 1;
            }
            verified_pairs += 1;
        }
    }

    assert_eq!(verified_pairs, 64);
    assert_eq!(seen_named, 8);
    for (idx, &seen) in seen_indexed.iter().enumerate().take(57).skip(1) {
        assert!(seen);
        assert!(color_from_1_to_56(idx as u8).is_some());
    }

    let roundtripped_bytes = wb.to_xlsx_bytes();
    let wb2 = WorkbookEngine::from_xlsx_bytes(&roundtripped_bytes).unwrap();
    for row in 1..=16u32 {
        for &(_, val_col) in &pair_cols {
            let addr = CellAddr::new(row, val_col).unwrap();
            assert_eq!(
                wb.get_formatted_cell(0usize, addr).unwrap(),
                wb2.get_formatted_cell(0usize, addr).unwrap()
            );
        }
    }
}

#[test]
fn workbook_engine_set_user_input_infers_formats_and_evaluates_formulas() {
    let mut wb = WorkbookEngine::new("Entry");
    let sid = wb.sheet_id("Entry").unwrap();

    wb.set_user_input(sid, CellAddr::from_a1("A1").unwrap(), "$1,250.50");
    wb.set_user_input(sid, CellAddr::from_a1("A2").unwrap(), "12.5%");
    wb.set_user_input(sid, CellAddr::from_a1("A3").unwrap(), "=A1*(1+A2)");
    wb.set_user_input(sid, CellAddr::from_a1("A4").unwrap(), "'0042");
    wb.set_user_input(sid, CellAddr::from_a1("A5").unwrap(), "3 1/4");

    assert_eq!(
        wb.get_formatted_cell("Entry", "A1").unwrap().text,
        "$1,250.50"
    );
    assert_eq!(wb.get_formatted_cell("Entry", "A2").unwrap().text, "12.50%");
    match wb.get("Entry", "A3").unwrap() {
        CellValue::Number(v) => assert!((v - 1406.8125).abs() < 1e-9),
        other => panic!("unexpected {:?}", other),
    }
    assert_eq!(wb.get_formatted_cell("Entry", "A4").unwrap().text, "0042");
    assert_eq!(wb.get_formatted_cell("Entry", "A5").unwrap().text, "3 1/4");

    wb.set_locale(GridLocaleId::DeDe);
    wb.set_user_input(sid, CellAddr::from_a1("B1").unwrap(), "2.500,75 €");
    assert_eq!(
        wb.get_formatted_cell("Entry", "B1").unwrap().text,
        "2.500,75 €"
    );
}
