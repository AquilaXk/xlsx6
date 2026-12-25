#![forbid(unsafe_code)]

use xlsx6_formula::{
    delete_sheet_in_expr, displace_cell_addr, displace_cell_rect, displace_expr, parse_formula,
    rename_sheet_in_expr, stringify_formula_a1, StructuralAction,
};
use xlsx6_grid::{CellAddr, CellRect, SheetId};

fn resolve_two_sheets(name: &str) -> Option<SheetId> {
    if name.eq_ignore_ascii_case("Sheet1") {
        Some(SheetId(0))
    } else if name.eq_ignore_ascii_case("Sheet2") {
        Some(SheetId(1))
    } else {
        None
    }
}

fn run_displace(raw: &str, f_sheet: u16, act: StructuralAction) -> String {
    let ast = parse_formula(raw).unwrap();
    let out = displace_expr(&ast, SheetId(f_sheet), &act, &resolve_two_sheets);
    stringify_formula_a1(&out)
}

#[test]
fn row_insert_and_delete_preserves_anchor_locks_and_shifts_ranges() {
    let anchors = [
        ("B5", "B", "", "5", ""),
        ("$B$5", "B", "$", "5", "$"),
        ("B$5", "B", "", "5", "$"),
        ("$B5", "B", "$", "5", ""),
    ];

    for (ref_str, col, col_lock, _row_str, row_lock) in anchors {
        let formula = format!("={ref_str}+1");

        // Insert above row 5 shifts row 5 -> 8, preserving exact $ locks
        let shifted = run_displace(
            &formula,
            0,
            StructuralAction::InsertRows {
                sheet: SheetId(0),
                at_row: 3,
                count: 3,
            },
        );
        assert_eq!(shifted, format!("={col_lock}{col}{row_lock}8+1"));

        // Insert at row 5 shifts row 5 -> 7
        let shifted_at = run_displace(
            &formula,
            0,
            StructuralAction::InsertRows {
                sheet: SheetId(0),
                at_row: 5,
                count: 2,
            },
        );
        assert_eq!(shifted_at, format!("={col_lock}{col}{row_lock}7+1"));

        // Insert below row 5 leaves formula untouched
        let untouched = run_displace(
            &formula,
            0,
            StructuralAction::InsertRows {
                sheet: SheetId(0),
                at_row: 6,
                count: 4,
            },
        );
        assert_eq!(untouched, formula);

        // Delete above row 5 shifts row 5 -> 3
        let del_above = run_displace(
            &formula,
            0,
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 2,
                count: 2,
            },
        );
        assert_eq!(del_above, format!("={col_lock}{col}{row_lock}3+1"));

        // Delete covering row 5 invalidates to #REF!
        let del_hit = run_displace(
            &formula,
            0,
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 4,
                count: 3,
            },
        );
        assert_eq!(del_hit, "=#REF!+1");

        // Structural action on Sheet2 must not alter Sheet1 local ref
        let other_sheet = run_displace(
            &formula,
            0,
            StructuralAction::DeleteRows {
                sheet: SheetId(1),
                at_row: 1,
                count: 10,
            },
        );
        assert_eq!(other_sheet, formula);
    }
}

#[test]
fn col_insert_and_delete_preserves_anchor_locks_and_invalidates_deleted_cols() {
    let anchors = [
        ("E4", "", "4", ""),
        ("$E$4", "$", "4", "$"),
        ("E$4", "", "4", "$"),
        ("$E4", "$", "4", ""),
    ];

    for (ref_str, col_lock, row, row_lock) in anchors {
        let formula = format!("={ref_str}*2");

        // Insert 2 cols at col C (3) -> E (5) shifts to G (7)
        let shifted = run_displace(
            &formula,
            0,
            StructuralAction::InsertCols {
                sheet: SheetId(0),
                at_col: 3,
                count: 2,
            },
        );
        assert_eq!(shifted, format!("={col_lock}G{row_lock}{row}*2"));

        // Insert 3 cols at col E (5) -> E shifts to H (8)
        let shifted_at = run_displace(
            &formula,
            0,
            StructuralAction::InsertCols {
                sheet: SheetId(0),
                at_col: 5,
                count: 3,
            },
        );
        assert_eq!(shifted_at, format!("={col_lock}H{row_lock}{row}*2"));

        // Insert right of E (col F = 6) -> unchanged
        let untouched = run_displace(
            &formula,
            0,
            StructuralAction::InsertCols {
                sheet: SheetId(0),
                at_col: 6,
                count: 5,
            },
        );
        assert_eq!(untouched, formula);

        // Delete cols B..C (2..3) -> E (5) shifts to C (3)
        let del_left = run_displace(
            &formula,
            0,
            StructuralAction::DeleteCols {
                sheet: SheetId(0),
                at_col: 2,
                count: 2,
            },
        );
        assert_eq!(del_left, format!("={col_lock}C{row_lock}{row}*2"));

        // Delete cols D..F (4..6) covering E (5) -> #REF!
        let del_hit = run_displace(
            &formula,
            0,
            StructuralAction::DeleteCols {
                sheet: SheetId(0),
                at_col: 4,
                count: 3,
            },
        );
        assert_eq!(del_hit, "=#REF!*2");
    }
}

#[test]
fn range_expand_shrink_and_full_invalidation_cases() {
    let cases = [
        // (formula, action, expected)
        (
            "=SUM(B3:D8)",
            StructuralAction::InsertRows {
                sheet: SheetId(0),
                at_row: 5,
                count: 3,
            },
            "=SUM(B3:D11)",
        ),
        (
            "=SUM(B3:D8)",
            StructuralAction::InsertRows {
                sheet: SheetId(0),
                at_row: 3,
                count: 2,
            },
            "=SUM(B5:D10)",
        ),
        (
            "=SUM(B3:D8)",
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 5,
                count: 2,
            },
            "=SUM(B3:D6)",
        ),
        (
            "=SUM(B3:D8)",
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 2,
                count: 3,
            },
            "=SUM(B2:D5)",
        ),
        (
            "=SUM(B3:D8)",
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 7,
                count: 4,
            },
            "=SUM(B3:D6)",
        ),
        (
            "=SUM(B3:D8)",
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 3,
                count: 6,
            },
            "=SUM(#REF!)",
        ),
        (
            "=SUM(C2:G10)",
            StructuralAction::InsertCols {
                sheet: SheetId(0),
                at_col: 5,
                count: 2,
            },
            "=SUM(C2:I10)",
        ),
        (
            "=SUM(C2:G10)",
            StructuralAction::DeleteCols {
                sheet: SheetId(0),
                at_col: 4,
                count: 2,
            },
            "=SUM(C2:E10)",
        ),
        (
            "=SUM(C2:G10)",
            StructuralAction::DeleteCols {
                sheet: SheetId(0),
                at_col: 3,
                count: 5,
            },
            "=SUM(#REF!)",
        ),
    ];

    for (formula, action, expected) in cases {
        assert_eq!(
            run_displace(formula, 0, action),
            expected,
            "range displacement failed for {formula} with {action:?}"
        );
    }
}

#[test]
fn insert_then_delete_rows_and_cols_is_exact_identity() {
    for &base_row in &[1u32, 3, 10, 25] {
        for &count in &[1u32, 2, 5, 10] {
            for &at_row in &[1u32, base_row, base_row + 2] {
                let end_row = base_row + 8;
                let f0 = format!("=SUM($B${base_row}:D{end_row})+E{base_row}#");
                let ins = StructuralAction::InsertRows {
                    sheet: SheetId(0),
                    at_row,
                    count,
                };
                let del = StructuralAction::DeleteRows {
                    sheet: SheetId(0),
                    at_row,
                    count,
                };
                let f1 = run_displace(&f0, 0, ins);
                assert_ne!(f1, f0, "insert should mutate {f0}");
                assert_eq!(run_displace(&f1, 0, del), f0, "roundtrip failed for {f0}");

                let rect0 = CellRect::new(base_row, 2, end_row, 4).unwrap();
                let rect1 = displace_cell_rect(rect0, SheetId(0), &ins).unwrap();
                assert_eq!(displace_cell_rect(rect1, SheetId(0), &del).unwrap(), rect0);

                let addr0 = CellAddr::new(base_row, 3).unwrap();
                let addr1 = displace_cell_addr(addr0, SheetId(0), &ins).unwrap();
                assert_eq!(displace_cell_addr(addr1, SheetId(0), &del).unwrap(), addr0);
            }
        }
    }

    for &at_col in &[1u16, 2, 4] {
        for &count in &[1u16, 3, 7] {
            let f0 = "=SUM($C$2:F10)+G5";
            let ins = StructuralAction::InsertCols {
                sheet: SheetId(0),
                at_col,
                count,
            };
            let del = StructuralAction::DeleteCols {
                sheet: SheetId(0),
                at_col,
                count,
            };
            let f1 = run_displace(f0, 0, ins);
            assert_ne!(f1, f0);
            assert_eq!(run_displace(&f1, 0, del), f0);
        }
    }
}

#[test]
fn full_row_full_col_move_and_cross_sheet_rename_delete() {
    assert_eq!(
        run_displace(
            "=SUM(3:8)",
            0,
            StructuralAction::InsertRows {
                sheet: SheetId(0),
                at_row: 5,
                count: 2
            }
        ),
        "=SUM(3:10)"
    );
    assert_eq!(
        run_displace(
            "=SUM(3:8)",
            0,
            StructuralAction::DeleteRows {
                sheet: SheetId(0),
                at_row: 2,
                count: 10
            }
        ),
        "=SUM(#REF!)"
    );
    assert_eq!(
        run_displace(
            "=SUM(C:F)",
            0,
            StructuralAction::InsertCols {
                sheet: SheetId(0),
                at_col: 4,
                count: 3
            }
        ),
        "=SUM(C:I)"
    );
    assert_eq!(
        run_displace(
            "=SUM(C:F)",
            0,
            StructuralAction::DeleteCols {
                sheet: SheetId(0),
                at_col: 3,
                count: 4
            }
        ),
        "=SUM(#REF!)"
    );
    assert_eq!(
        run_displace(
            "=B5+B2",
            0,
            StructuralAction::MoveRows {
                sheet: SheetId(0),
                src_row: 5,
                count: 2,
                dst_row: 1
            }
        ),
        "=B1+B4"
    );
    assert_eq!(
        run_displace(
            "=D3+B3",
            0,
            StructuralAction::MoveCols {
                sheet: SheetId(0),
                src_col: 4,
                count: 1,
                dst_col: 2
            }
        ),
        "=B3+C3"
    );

    // Cross-sheet displacement only affects matching target sheet
    assert_eq!(
        run_displace(
            "=Sheet2!B5+A5",
            0,
            StructuralAction::InsertRows {
                sheet: SheetId(1),
                at_row: 2,
                count: 3
            }
        ),
        "=Sheet2!B8+A5"
    );

    // Sheet rename (including spaces requiring single quotes) and sheet deletion -> #REF!
    let cross = parse_formula("=SUM(Sheet2!A1:B5)+Sheet1!C3").unwrap();
    let renamed = rename_sheet_in_expr(&cross, "Sheet2", "Q1 Summary");
    assert_eq!(
        stringify_formula_a1(&renamed),
        "=SUM('Q1 Summary'!A1:B5)+Sheet1!C3"
    );
    let deleted = delete_sheet_in_expr(&cross, "Sheet2");
    assert_eq!(stringify_formula_a1(&deleted), "=SUM(#REF!)+Sheet1!C3");
}
