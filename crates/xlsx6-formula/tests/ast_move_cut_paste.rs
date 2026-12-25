#![forbid(unsafe_code)]

use xlsx6_formula::{
    autofill_expr_tile, copy_formula_string_with_offset, delete_sheet_in_expr,
    needs_sheet_single_quotes, parse_formula, parse_r1c1_formula, quote_sheet_name,
    rename_defined_name_in_expr, rename_sheet_in_expr, rename_table_in_expr,
    rewrite_expr_for_cut_paste, stringify_formula_a1, stringify_formula_r1c1, translate_expr_copy,
    CutPasteSpec, FillAxisDirection,
};
use xlsx6_grid::{CellAddr, CellRect, SheetId};

fn resolve_s(name: &str) -> Option<SheetId> {
    match name.to_ascii_lowercase().as_str() {
        "sheet1" => Some(SheetId(0)),
        "sheet2" => Some(SheetId(1)),
        "2026 q1" => Some(SheetId(2)),
        _ => None,
    }
}

fn name_of_s(id: SheetId) -> Option<String> {
    match id.0 {
        0 => Some("Sheet1".to_owned()),
        1 => Some("Sheet2".to_owned()),
        2 => Some("2026 Q1".to_owned()),
        _ => None,
    }
}

#[test]
fn copy_paste_mixed_locks_offset_grid() {
    let base_f = "=E10+$E10+E$10+$E$10+SUM(E10:$G$20)";
    let ast = parse_formula(base_f).unwrap();

    for &dr in &[-5i64, -2, -1, 0, 1, 3, 10, 50] {
        for &dc in &[-3i64, -1, 0, 1, 2, 8] {
            let r = (10 + dr) as u32;
            let c = (5 + dc) as u16;
            let col_a1 = CellAddr::new(1, c).unwrap().to_a1();
            let col_s = col_a1.trim_end_matches('1');
            let expected = format!("={col_s}{r}+$E{r}+{col_s}$10+$E$10+SUM({col_s}{r}:$G$20)");

            let got_str = copy_formula_string_with_offset(base_f, dr, dc).unwrap();
            assert_eq!(got_str, expected, "offset ({dr}, {dc})");

            let moved = translate_expr_copy(&ast, dr, dc);
            assert_eq!(
                stringify_formula_a1(&moved),
                expected,
                "AST offset ({dr}, {dc})"
            );
        }
    }
}

#[test]
fn r1c1_parse_and_roundtrip_matrix() {
    let bases = [
        CellAddr::new(1, 1).unwrap(),
        CellAddr::new(5, 5).unwrap(),
        CellAddr::new(12, 8).unwrap(),
        CellAddr::new(100, 27).unwrap(),
    ];
    let formulas = [
        "=A1+B2",
        "=$A$1+$B2+C$3",
        "=SUM($B$2:E10)",
        "=IF(A1>0,B$2,$C3)",
        "=INDEX($A$1:$D$20,ROW(),2)",
        "=Sheet2!$A$1+Sheet2!C4",
    ];
    for base in bases {
        for src in formulas {
            let ast = parse_formula(src).unwrap();
            let r1c1 = stringify_formula_r1c1(&ast, base);
            let back = parse_r1c1_formula(&r1c1, base)
                .unwrap_or_else(|e| panic!("R1C1 failed at {base:?} for {src} -> {r1c1}: {e:?}"));
            assert_eq!(stringify_formula_a1(&back), src);
        }
    }
}

#[test]
fn cut_paste_same_sheet_and_cross_sheet_formula_laws() {
    let spec_same = CutPasteSpec {
        src_sheet: SheetId(0),
        src_rect: CellRect::from_a1_range("B2:C4").unwrap(),
        dst_sheet: SheetId(0),
        dst_top_left: CellAddr::from_a1("F10").unwrap(),
    };
    let obs = parse_formula("=SUM($B$2:$C$4)+$B$2+D5+F10").unwrap();
    let obs_after =
        rewrite_expr_for_cut_paste(&obs, SheetId(0), false, &spec_same, &resolve_s, &name_of_s);
    assert_eq!(
        stringify_formula_a1(&obs_after),
        "=SUM($F$10:$G$12)+$F$10+D5+#REF!"
    );

    let partial = parse_formula("=SUM(A1:C4)").unwrap();
    let partial_after = rewrite_expr_for_cut_paste(
        &partial,
        SheetId(0),
        false,
        &spec_same,
        &resolve_s,
        &name_of_s,
    );
    assert_eq!(stringify_formula_a1(&partial_after), "=SUM(A1:C4)");

    let spec_cross = CutPasteSpec {
        src_sheet: SheetId(0),
        src_rect: CellRect::from_a1_range("B2:C3").unwrap(),
        dst_sheet: SheetId(2),
        dst_top_left: CellAddr::from_a1("D5").unwrap(),
    };
    let cut_f = parse_formula("=B2+A1+Sheet2!E4").unwrap();
    let cut_moved = rewrite_expr_for_cut_paste(
        &cut_f,
        SheetId(0),
        true,
        &spec_cross,
        &resolve_s,
        &name_of_s,
    );
    assert_eq!(stringify_formula_a1(&cut_moved), "=D5+Sheet1!A1+Sheet2!E4");

    let ext_obs = parse_formula("=SUM(B2:C3)").unwrap();
    let ext_after = rewrite_expr_for_cut_paste(
        &ext_obs,
        SheetId(0),
        false,
        &spec_cross,
        &resolve_s,
        &name_of_s,
    );
    assert_eq!(stringify_formula_a1(&ext_after), "=SUM('2026 Q1'!D5:E6)");
}

#[test]
fn autofill_tiling_all_four_directions_and_sheet_rename_delete() {
    let src_rect = CellRect::from_a1_range("C3:D4").unwrap();
    let grid = vec![
        vec![
            Some(parse_formula("=A3+$B$1").unwrap()),
            Some(parse_formula("=B3*2").unwrap()),
        ],
        vec![
            Some(parse_formula("=A4+$B$2").unwrap()),
            Some(parse_formula("=B4*3").unwrap()),
        ],
    ];
    let down = autofill_expr_tile(
        src_rect,
        &grid,
        CellRect::from_a1_range("C3:D8").unwrap(),
        FillAxisDirection::Down,
    );
    assert_eq!(down.len(), 8);
    assert_eq!(down[0].target_addr.to_a1(), "C5");
    assert_eq!(down[0].formula_a1, "=A5+$B$1");
    assert_eq!(down[2].target_addr.to_a1(), "C6");
    assert_eq!(down[2].formula_a1, "=A6+$B$2");

    let up = autofill_expr_tile(
        src_rect,
        &grid,
        CellRect::from_a1_range("C1:D4").unwrap(),
        FillAxisDirection::Up,
    );
    assert_eq!(up.len(), 4);
    assert_eq!(up[0].target_addr.to_a1(), "C1");
    assert_eq!(up[0].formula_a1, "=A1+$B$1");

    for (raw_sh, needs_q, expected_q) in [
        ("Sales", false, "Sales"),
        ("2026 Q1", true, "'2026 Q1'"),
        ("A1", true, "'A1'"),
        ("R1C1", true, "'R1C1'"),
        ("TRUE", true, "'TRUE'"),
        ("Bob's Tab", true, "'Bob''s Tab'"),
    ] {
        assert_eq!(needs_sheet_single_quotes(raw_sh), needs_q);
        assert_eq!(quote_sheet_name(raw_sh), expected_q);
    }

    let f0 = parse_formula("=SUM(OldSheet!A1:B5)+OldTax*OldTbl[Amount]").unwrap();
    let f1 = rename_sheet_in_expr(&f0, "OldSheet", "2026 Q1");
    let f2 = rename_defined_name_in_expr(&f1, "OldTax", "VatRate");
    let f3 = rename_table_in_expr(&f2, "OldTbl", "LedgerTbl");
    assert_eq!(
        stringify_formula_a1(&f3),
        "=SUM('2026 Q1'!A1:B5)+VatRate*LedgerTbl[Amount]"
    );
    let f_del = delete_sheet_in_expr(&f3, "2026 Q1");
    assert_eq!(
        stringify_formula_a1(&f_del),
        "=SUM(#REF!)+VatRate*LedgerTbl[Amount]"
    );
}
