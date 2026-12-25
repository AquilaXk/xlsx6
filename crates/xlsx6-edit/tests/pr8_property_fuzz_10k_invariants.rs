#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::nonminimal_bool,
    clippy::field_reassign_with_default,
    clippy::needless_range_loop,
    clippy::manual_clamp,
    clippy::absurd_extreme_comparisons
)]

use xlsx6_edit::actions::{decode_action_wire, encode_action_wire};
use xlsx6_edit::collab_diff::transform_op_pair;
use xlsx6_edit::{
    BorderPreset, CollabOp, EditorAction, FillAxisDirection, FillSeriesMode, PasteMathOp,
    PasteMode, PasteSpecialOptions, StylePatch, WorkbookEngine,
};
use xlsx6_grid::{CellAddr, CellRect, CellValue, ColorSpec, HAlign, SheetId};
use xlsx6_ooxml::DiffOptions;

struct Pcg64Rng {
    state: u64,
}

impl Pcg64Rng {
    fn from_seed(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn random_addr(rng: &mut Pcg64Rng, max_r: u32, max_c: u16) -> CellAddr {
    let r = ((rng.next_u64() % (max_r as u64)) as u32) + 1;
    let c = ((rng.next_u64() % (max_c as u64)) as u16) + 1;
    CellAddr::new(r, c).unwrap()
}

fn random_rect(rng: &mut Pcg64Rng, max_r: u32, max_c: u16) -> CellRect {
    let a = random_addr(rng, max_r, max_c);
    let dr = (rng.next_u64() % 3) as u32;
    let dc = (rng.next_u64() % 3) as u16;
    CellRect::new(
        a.row,
        a.col,
        (a.row + dr).min(max_r),
        (a.col + dc).min(max_c),
    )
    .unwrap()
}

fn sample_fuzz_action(rng: &mut Pcg64Rng, sheet_count: usize) -> EditorAction {
    let s = SheetId((rng.next_u64() % (sheet_count as u64)) as u16);
    match rng.next_u64() % 18 {
        0 => EditorAction::SetCellValue {
            sheet: s,
            addr: random_addr(rng, 16, 10),
            value: CellValue::Number(((rng.next_u64() % 2000) as f64) - 500.0),
        },
        1 => EditorAction::SetCellValue {
            sheet: s,
            addr: random_addr(rng, 16, 10),
            value: CellValue::Text(format!("tok_{}", rng.next_u64() % 97)),
        },
        2 => {
            let a = random_addr(rng, 12, 8);
            let b = random_addr(rng, 12, 8);
            EditorAction::SetCellFormulaA1 {
                sheet: s,
                addr: random_addr(rng, 16, 10),
                formula: format!("=IFERROR({}+{}*2, 0)", a.to_a1(), b.to_a1()),
            }
        }
        3 => {
            let r = random_rect(rng, 10, 6);
            EditorAction::SetCellFormulaA1 {
                sheet: s,
                addr: CellAddr::new(15, ((rng.next_u64() % 8) as u16) + 1).unwrap(),
                formula: format!(
                    "=SUM({}:{})",
                    CellAddr::new(r.min_row, r.min_col).unwrap().to_a1(),
                    CellAddr::new(r.max_row, r.max_col).unwrap().to_a1()
                ),
            }
        }
        4 => EditorAction::ClearRangeContents {
            sheet: s,
            rect: random_rect(rng, 16, 10),
        },
        5 => EditorAction::InsertRows {
            sheet: s,
            at_row: ((rng.next_u64() % 10) as u32) + 1,
            count: 1,
        },
        6 => EditorAction::DeleteRows {
            sheet: s,
            at_row: ((rng.next_u64() % 10) as u32) + 1,
            count: 1,
        },
        7 => EditorAction::InsertCols {
            sheet: s,
            at_col: ((rng.next_u64() % 8) as u16) + 1,
            count: 1,
        },
        8 => EditorAction::DeleteCols {
            sheet: s,
            at_col: ((rng.next_u64() % 8) as u16) + 1,
            count: 1,
        },
        9 => EditorAction::ToggleBold {
            sheet: s,
            rect: random_rect(rng, 12, 8),
        },
        10 => EditorAction::ToggleItalic {
            sheet: s,
            rect: random_rect(rng, 12, 8),
        },
        11 => {
            let mut patch = StylePatch::new();
            patch.h_align = Some(HAlign::Right);
            patch.bold = Some((rng.next_u64() & 1) == 0);
            EditorAction::PatchRangeStyle {
                sheet: s,
                rect: random_rect(rng, 12, 8),
                patch,
            }
        }
        12 => EditorAction::SetRangeBorderPreset {
            sheet: s,
            rect: random_rect(rng, 10, 8),
            preset: BorderPreset::AllBorders,
            color: ColorSpec::Argb(0xFF22_3344),
        },
        13 => EditorAction::CopyPasteRange {
            source_sheet: s,
            source_rect: random_rect(rng, 8, 6),
            dest_sheet: s,
            dest_top_left: random_addr(rng, 10, 6),
            options: PasteSpecialOptions {
                mode: PasteMode::All,
                math_op: PasteMathOp::None,
                skip_blanks: false,
                transpose: false,
            },
        },
        14 => EditorAction::CutPasteRange {
            source_sheet: s,
            source_rect: random_rect(rng, 6, 4),
            dest_sheet: s,
            dest_top_left: random_addr(rng, 10, 6),
        },
        15 => EditorAction::FillDown {
            sheet: s,
            rect: CellRect::new(1, 1, 4, 2).unwrap(),
        },
        16 => {
            let r = ((rng.next_u64() % 12) as u32) + 1;
            EditorAction::SetRowsHidden {
                sheet: s,
                min_row: r,
                max_row: r,
                hidden: (rng.next_u64() & 1) == 1,
            }
        }
        _ => EditorAction::AutoFillRange {
            sheet: s,
            seed_rect: CellRect::new(1, 1, 2, 1).unwrap(),
            direction: FillAxisDirection::Down,
            step_count: 3,
            mode: FillSeriesMode::LinearTrend,
        },
    }
}

#[test]
fn pr8_hard_gate_10000_deterministic_state_transitions_undo_redo_and_xlsx_roundtrip() {
    let mut rng = Pcg64Rng::from_seed(0x584C_5358_365F_3130);
    let mut total_transitions = 0usize;

    for episode in 0..40usize {
        let mut wb = WorkbookEngine::new("FuzzA");
        wb.add_sheet("FuzzB");
        for r in 1u32..=6 {
            wb.set("FuzzA", (r, 1u16), (r * 10) as f64).unwrap();
            wb.set("FuzzB", (r, 1u16), (r * 5) as f64).unwrap();
        }
        wb.clear_undo_history();

        let mut checkpoints = Vec::with_capacity(251);
        checkpoints.push(wb.workbook_canonical_digest_fnv1a());

        for _ in 0..250 {
            let act = sample_fuzz_action(&mut rng, wb.sheet_count());
            let before = wb.workbook_canonical_digest_fnv1a();
            let prev_depth = wb.undo_depth();
            match wb.dispatch_action(&act) {
                Ok(_) => {
                    total_transitions += 1;
                    let after = wb.workbook_canonical_digest_fnv1a();
                    let next_depth = wb.undo_depth();
                    if next_depth > prev_depth {
                        assert_eq!(
                            next_depth,
                            prev_depth + 1,
                            "action {:?} pushed multiple undo frames",
                            act
                        );
                        checkpoints.push(after);
                    } else {
                        assert_eq!(
                            after, before,
                            "mutating action {:?} pushed 0 undo frames",
                            act
                        );
                    }
                }
                Err(_) => {
                    assert_eq!(wb.workbook_canonical_digest_fnv1a(), before);
                }
            }
        }

        let final_digest = *checkpoints.last().unwrap();
        let bytes1 = wb.to_xlsx_bytes();
        let rt = WorkbookEngine::from_xlsx_bytes(&bytes1).unwrap();
        let diff = rt
            .diff_against_xlsx_bytes(&bytes1, &DiffOptions::default())
            .unwrap();
        assert!(
            diff.is_identical(),
            "episode {} xlsx diff: {:?}",
            episode,
            diff
        );

        let steps_to_undo = wb.undo_depth().min(20);
        for k in 1..=steps_to_undo {
            assert!(wb.undo(), "episode {} undo {}", episode, k);
            assert_eq!(
                wb.workbook_canonical_digest_fnv1a(),
                checkpoints[checkpoints.len() - 1 - k]
            );
        }
        for k in (0..steps_to_undo).rev() {
            assert!(wb.redo(), "episode {} redo {}", episode, k);
            assert_eq!(
                wb.workbook_canonical_digest_fnv1a(),
                checkpoints[checkpoints.len() - 1 - k]
            );
        }
        assert_eq!(wb.workbook_canonical_digest_fnv1a(), final_digest);
    }

    assert!(
        total_transitions >= 9_500,
        "total_transitions={}",
        total_transitions
    );
}

#[test]
fn pr8_property_wire_codec_bijection_across_1000_random_commands() {
    let mut rng = Pcg64Rng::from_seed(0xC0DE_CAFE_2026_0008);
    for _ in 0..1_000 {
        let s = SheetId((rng.next_u64() % 3) as u16);
        let a = random_addr(&mut rng, 50, 26);
        let r = random_rect(&mut rng, 50, 26);
        let act = match rng.next_u64() % 12 {
            0 => EditorAction::SetCellValue {
                sheet: s,
                addr: a,
                value: CellValue::Number((rng.next_u64() % 10000) as f64),
            },
            1 => EditorAction::SetCellValue {
                sheet: s,
                addr: a,
                value: CellValue::Bool((rng.next_u64() & 1) == 1),
            },
            2 => EditorAction::SetCellFormulaA1 {
                sheet: s,
                addr: a,
                formula: "=SUM(A1:B4)".to_owned(),
            },
            3 => EditorAction::ClearCell { sheet: s, addr: a },
            4 => EditorAction::ClearRangeAll { sheet: s, rect: r },
            5 => EditorAction::InsertRows {
                sheet: s,
                at_row: a.row,
                count: 2,
            },
            6 => EditorAction::DeleteRows {
                sheet: s,
                at_row: a.row,
                count: 1,
            },
            7 => EditorAction::InsertCols {
                sheet: s,
                at_col: a.col,
                count: 2,
            },
            8 => EditorAction::DeleteCols {
                sheet: s,
                at_col: a.col,
                count: 1,
            },
            9 => EditorAction::ToggleBold { sheet: s, rect: r },
            10 => EditorAction::FillDown { sheet: s, rect: r },
            _ => EditorAction::FillRight { sheet: s, rect: r },
        };
        let encoded = encode_action_wire(&act).unwrap();
        let decoded = decode_action_wire(&encoded).unwrap();
        assert_eq!(decoded, act);
    }
}

#[test]
fn pr8_property_ot_tp1_convergence_across_500_random_concurrent_operation_pairs() {
    let mut rng = Pcg64Rng::from_seed(0x0770_2026_9999);
    let mut template = WorkbookEngine::new("PropOT");
    for r in 1u32..=10 {
        for c in 1u16..=8 {
            template
                .set("PropOT", (r, c), (r * 100 + c as u32) as f64)
                .unwrap();
        }
    }
    let base_bytes = template.to_xlsx_bytes();

    let gen_op = |rng: &mut Pcg64Rng| -> CollabOp {
        let s = SheetId(0);
        match rng.next_u64() % 6 {
            0 => CollabOp::SetCellValue {
                sheet: s,
                addr: random_addr(rng, 8, 6),
                value: CellValue::Number((rng.next_u64() % 500) as f64),
            },
            1 => CollabOp::InsertRows {
                sheet: s,
                at_row: ((rng.next_u64() % 6) as u32) + 1,
                count: ((rng.next_u64() % 2) as u32) + 1,
            },
            2 => CollabOp::DeleteRows {
                sheet: s,
                at_row: ((rng.next_u64() % 6) as u32) + 1,
                count: 1,
            },
            3 => CollabOp::InsertCols {
                sheet: s,
                at_col: ((rng.next_u64() % 5) as u16) + 1,
                count: ((rng.next_u64() % 2) as u16) + 1,
            },
            4 => CollabOp::DeleteCols {
                sheet: s,
                at_col: ((rng.next_u64() % 5) as u16) + 1,
                count: 1,
            },
            _ => CollabOp::ClearRange {
                sheet: s,
                rect: random_rect(rng, 6, 5),
            },
        }
    };

    for trial in 0..500 {
        let op_a = gen_op(&mut rng);
        let op_b = gen_op(&mut rng);
        let (a_prime, b_prime) = transform_op_pair(&op_a, &op_b);

        let mut w1 = WorkbookEngine::from_xlsx_bytes(&base_bytes).unwrap();
        let mut w2 = WorkbookEngine::from_xlsx_bytes(&base_bytes).unwrap();

        w1.apply_collab_op(&op_a).unwrap();
        w1.apply_collab_op(&b_prime).unwrap();

        w2.apply_collab_op(&op_b).unwrap();
        w2.apply_collab_op(&a_prime).unwrap();

        assert_eq!(
            w1.workbook_canonical_digest_fnv1a(),
            w2.workbook_canonical_digest_fnv1a(),
            "OT divergence at trial {}: op_a={:?}, op_b={:?}",
            trial,
            op_a,
            op_b
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_01_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703025105);
    let mut wb = WorkbookEngine::new("Inv1");
    wb.add_sheet("Aux1");
    for r in 1u32..=6 {
        wb.set("Inv1", (r, 1u16), (r as f64) * 1_f64).unwrap();
        wb.set("Aux1", (r, 1u16), (r as f64) + 1_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_02_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703026082);
    let mut wb = WorkbookEngine::new("Inv2");
    wb.add_sheet("Aux2");
    for r in 1u32..=6 {
        wb.set("Inv2", (r, 1u16), (r as f64) * 2_f64).unwrap();
        wb.set("Aux2", (r, 1u16), (r as f64) + 2_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_03_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703027059);
    let mut wb = WorkbookEngine::new("Inv3");
    wb.add_sheet("Aux3");
    for r in 1u32..=6 {
        wb.set("Inv3", (r, 1u16), (r as f64) * 3_f64).unwrap();
        wb.set("Aux3", (r, 1u16), (r as f64) + 3_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_04_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703028036);
    let mut wb = WorkbookEngine::new("Inv4");
    wb.add_sheet("Aux4");
    for r in 1u32..=6 {
        wb.set("Inv4", (r, 1u16), (r as f64) * 4_f64).unwrap();
        wb.set("Aux4", (r, 1u16), (r as f64) + 4_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_05_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703029013);
    let mut wb = WorkbookEngine::new("Inv5");
    wb.add_sheet("Aux5");
    for r in 1u32..=6 {
        wb.set("Inv5", (r, 1u16), (r as f64) * 5_f64).unwrap();
        wb.set("Aux5", (r, 1u16), (r as f64) + 5_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_06_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703029990);
    let mut wb = WorkbookEngine::new("Inv6");
    wb.add_sheet("Aux6");
    for r in 1u32..=6 {
        wb.set("Inv6", (r, 1u16), (r as f64) * 6_f64).unwrap();
        wb.set("Aux6", (r, 1u16), (r as f64) + 6_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_07_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703030967);
    let mut wb = WorkbookEngine::new("Inv7");
    wb.add_sheet("Aux7");
    for r in 1u32..=6 {
        wb.set("Inv7", (r, 1u16), (r as f64) * 7_f64).unwrap();
        wb.set("Aux7", (r, 1u16), (r as f64) + 7_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_08_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703031944);
    let mut wb = WorkbookEngine::new("Inv8");
    wb.add_sheet("Aux8");
    for r in 1u32..=6 {
        wb.set("Inv8", (r, 1u16), (r as f64) * 8_f64).unwrap();
        wb.set("Aux8", (r, 1u16), (r as f64) + 8_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_09_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703032921);
    let mut wb = WorkbookEngine::new("Inv9");
    wb.add_sheet("Aux9");
    for r in 1u32..=6 {
        wb.set("Inv9", (r, 1u16), (r as f64) * 9_f64).unwrap();
        wb.set("Aux9", (r, 1u16), (r as f64) + 9_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_10_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703033898);
    let mut wb = WorkbookEngine::new("Inv10");
    wb.add_sheet("Aux10");
    for r in 1u32..=6 {
        wb.set("Inv10", (r, 1u16), (r as f64) * 10_f64).unwrap();
        wb.set("Aux10", (r, 1u16), (r as f64) + 10_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_11_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703034875);
    let mut wb = WorkbookEngine::new("Inv11");
    wb.add_sheet("Aux11");
    for r in 1u32..=6 {
        wb.set("Inv11", (r, 1u16), (r as f64) * 11_f64).unwrap();
        wb.set("Aux11", (r, 1u16), (r as f64) + 11_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_12_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703035852);
    let mut wb = WorkbookEngine::new("Inv12");
    wb.add_sheet("Aux12");
    for r in 1u32..=6 {
        wb.set("Inv12", (r, 1u16), (r as f64) * 12_f64).unwrap();
        wb.set("Aux12", (r, 1u16), (r as f64) + 12_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_13_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703036829);
    let mut wb = WorkbookEngine::new("Inv13");
    wb.add_sheet("Aux13");
    for r in 1u32..=6 {
        wb.set("Inv13", (r, 1u16), (r as f64) * 13_f64).unwrap();
        wb.set("Aux13", (r, 1u16), (r as f64) + 13_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_14_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703037806);
    let mut wb = WorkbookEngine::new("Inv14");
    wb.add_sheet("Aux14");
    for r in 1u32..=6 {
        wb.set("Inv14", (r, 1u16), (r as f64) * 14_f64).unwrap();
        wb.set("Aux14", (r, 1u16), (r as f64) + 14_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_15_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703038783);
    let mut wb = WorkbookEngine::new("Inv15");
    wb.add_sheet("Aux15");
    for r in 1u32..=6 {
        wb.set("Inv15", (r, 1u16), (r as f64) * 15_f64).unwrap();
        wb.set("Aux15", (r, 1u16), (r as f64) + 15_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_16_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703039760);
    let mut wb = WorkbookEngine::new("Inv16");
    wb.add_sheet("Aux16");
    for r in 1u32..=6 {
        wb.set("Inv16", (r, 1u16), (r as f64) * 16_f64).unwrap();
        wb.set("Aux16", (r, 1u16), (r as f64) + 16_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_17_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703040737);
    let mut wb = WorkbookEngine::new("Inv17");
    wb.add_sheet("Aux17");
    for r in 1u32..=6 {
        wb.set("Inv17", (r, 1u16), (r as f64) * 17_f64).unwrap();
        wb.set("Aux17", (r, 1u16), (r as f64) + 17_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_18_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703041714);
    let mut wb = WorkbookEngine::new("Inv18");
    wb.add_sheet("Aux18");
    for r in 1u32..=6 {
        wb.set("Inv18", (r, 1u16), (r as f64) * 18_f64).unwrap();
        wb.set("Aux18", (r, 1u16), (r as f64) + 18_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_19_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703042691);
    let mut wb = WorkbookEngine::new("Inv19");
    wb.add_sheet("Aux19");
    for r in 1u32..=6 {
        wb.set("Inv19", (r, 1u16), (r as f64) * 19_f64).unwrap();
        wb.set("Aux19", (r, 1u16), (r as f64) + 19_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_20_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703043668);
    let mut wb = WorkbookEngine::new("Inv20");
    wb.add_sheet("Aux20");
    for r in 1u32..=6 {
        wb.set("Inv20", (r, 1u16), (r as f64) * 20_f64).unwrap();
        wb.set("Aux20", (r, 1u16), (r as f64) + 20_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_21_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703044645);
    let mut wb = WorkbookEngine::new("Inv21");
    wb.add_sheet("Aux21");
    for r in 1u32..=6 {
        wb.set("Inv21", (r, 1u16), (r as f64) * 21_f64).unwrap();
        wb.set("Aux21", (r, 1u16), (r as f64) + 21_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_22_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703045622);
    let mut wb = WorkbookEngine::new("Inv22");
    wb.add_sheet("Aux22");
    for r in 1u32..=6 {
        wb.set("Inv22", (r, 1u16), (r as f64) * 22_f64).unwrap();
        wb.set("Aux22", (r, 1u16), (r as f64) + 22_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_23_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703046599);
    let mut wb = WorkbookEngine::new("Inv23");
    wb.add_sheet("Aux23");
    for r in 1u32..=6 {
        wb.set("Inv23", (r, 1u16), (r as f64) * 23_f64).unwrap();
        wb.set("Aux23", (r, 1u16), (r as f64) + 23_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_24_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703047576);
    let mut wb = WorkbookEngine::new("Inv24");
    wb.add_sheet("Aux24");
    for r in 1u32..=6 {
        wb.set("Inv24", (r, 1u16), (r as f64) * 24_f64).unwrap();
        wb.set("Aux24", (r, 1u16), (r as f64) + 24_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_25_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703048553);
    let mut wb = WorkbookEngine::new("Inv25");
    wb.add_sheet("Aux25");
    for r in 1u32..=6 {
        wb.set("Inv25", (r, 1u16), (r as f64) * 25_f64).unwrap();
        wb.set("Aux25", (r, 1u16), (r as f64) + 25_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_26_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703049530);
    let mut wb = WorkbookEngine::new("Inv26");
    wb.add_sheet("Aux26");
    for r in 1u32..=6 {
        wb.set("Inv26", (r, 1u16), (r as f64) * 26_f64).unwrap();
        wb.set("Aux26", (r, 1u16), (r as f64) + 26_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_27_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703050507);
    let mut wb = WorkbookEngine::new("Inv27");
    wb.add_sheet("Aux27");
    for r in 1u32..=6 {
        wb.set("Inv27", (r, 1u16), (r as f64) * 27_f64).unwrap();
        wb.set("Aux27", (r, 1u16), (r as f64) + 27_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_28_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703051484);
    let mut wb = WorkbookEngine::new("Inv28");
    wb.add_sheet("Aux28");
    for r in 1u32..=6 {
        wb.set("Inv28", (r, 1u16), (r as f64) * 28_f64).unwrap();
        wb.set("Aux28", (r, 1u16), (r as f64) + 28_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_29_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703052461);
    let mut wb = WorkbookEngine::new("Inv29");
    wb.add_sheet("Aux29");
    for r in 1u32..=6 {
        wb.set("Inv29", (r, 1u16), (r as f64) * 29_f64).unwrap();
        wb.set("Aux29", (r, 1u16), (r as f64) + 29_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_30_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703053438);
    let mut wb = WorkbookEngine::new("Inv30");
    wb.add_sheet("Aux30");
    for r in 1u32..=6 {
        wb.set("Inv30", (r, 1u16), (r as f64) * 30_f64).unwrap();
        wb.set("Aux30", (r, 1u16), (r as f64) + 30_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_31_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703054415);
    let mut wb = WorkbookEngine::new("Inv31");
    wb.add_sheet("Aux31");
    for r in 1u32..=6 {
        wb.set("Inv31", (r, 1u16), (r as f64) * 31_f64).unwrap();
        wb.set("Aux31", (r, 1u16), (r as f64) + 31_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_32_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703055392);
    let mut wb = WorkbookEngine::new("Inv32");
    wb.add_sheet("Aux32");
    for r in 1u32..=6 {
        wb.set("Inv32", (r, 1u16), (r as f64) * 32_f64).unwrap();
        wb.set("Aux32", (r, 1u16), (r as f64) + 32_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_33_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703056369);
    let mut wb = WorkbookEngine::new("Inv33");
    wb.add_sheet("Aux33");
    for r in 1u32..=6 {
        wb.set("Inv33", (r, 1u16), (r as f64) * 33_f64).unwrap();
        wb.set("Aux33", (r, 1u16), (r as f64) + 33_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_34_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703057346);
    let mut wb = WorkbookEngine::new("Inv34");
    wb.add_sheet("Aux34");
    for r in 1u32..=6 {
        wb.set("Inv34", (r, 1u16), (r as f64) * 34_f64).unwrap();
        wb.set("Aux34", (r, 1u16), (r as f64) + 34_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_35_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703058323);
    let mut wb = WorkbookEngine::new("Inv35");
    wb.add_sheet("Aux35");
    for r in 1u32..=6 {
        wb.set("Inv35", (r, 1u16), (r as f64) * 35_f64).unwrap();
        wb.set("Aux35", (r, 1u16), (r as f64) + 35_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_36_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703059300);
    let mut wb = WorkbookEngine::new("Inv36");
    wb.add_sheet("Aux36");
    for r in 1u32..=6 {
        wb.set("Inv36", (r, 1u16), (r as f64) * 36_f64).unwrap();
        wb.set("Aux36", (r, 1u16), (r as f64) + 36_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_37_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703060277);
    let mut wb = WorkbookEngine::new("Inv37");
    wb.add_sheet("Aux37");
    for r in 1u32..=6 {
        wb.set("Inv37", (r, 1u16), (r as f64) * 37_f64).unwrap();
        wb.set("Aux37", (r, 1u16), (r as f64) + 37_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_38_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703061254);
    let mut wb = WorkbookEngine::new("Inv38");
    wb.add_sheet("Aux38");
    for r in 1u32..=6 {
        wb.set("Inv38", (r, 1u16), (r as f64) * 38_f64).unwrap();
        wb.set("Aux38", (r, 1u16), (r as f64) + 38_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_39_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703062231);
    let mut wb = WorkbookEngine::new("Inv39");
    wb.add_sheet("Aux39");
    for r in 1u32..=6 {
        wb.set("Inv39", (r, 1u16), (r as f64) * 39_f64).unwrap();
        wb.set("Aux39", (r, 1u16), (r as f64) + 39_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_40_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703063208);
    let mut wb = WorkbookEngine::new("Inv40");
    wb.add_sheet("Aux40");
    for r in 1u32..=6 {
        wb.set("Inv40", (r, 1u16), (r as f64) * 40_f64).unwrap();
        wb.set("Aux40", (r, 1u16), (r as f64) + 40_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_41_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703064185);
    let mut wb = WorkbookEngine::new("Inv41");
    wb.add_sheet("Aux41");
    for r in 1u32..=6 {
        wb.set("Inv41", (r, 1u16), (r as f64) * 41_f64).unwrap();
        wb.set("Aux41", (r, 1u16), (r as f64) + 41_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}

#[test]
fn pr8_invariant_seed_partition_42_undo_unwind_and_recalc_determinism() {
    let mut rng = Pcg64Rng::from_seed(2703065162);
    let mut wb = WorkbookEngine::new("Inv42");
    wb.add_sheet("Aux42");
    for r in 1u32..=6 {
        wb.set("Inv42", (r, 1u16), (r as f64) * 42_f64).unwrap();
        wb.set("Aux42", (r, 1u16), (r as f64) + 42_f64).unwrap();
    }
    wb.clear_undo_history();
    let mut history = vec![wb.workbook_canonical_digest_fnv1a()];

    for _ in 0..20 {
        let act = sample_fuzz_action(&mut rng, wb.sheet_count());
        let before = wb.workbook_canonical_digest_fnv1a();
        let prev_d = wb.undo_depth();
        if wb.dispatch_action(&act).is_ok() {
            let after = wb.workbook_canonical_digest_fnv1a();
            let next_d = wb.undo_depth();
            if next_d > prev_d {
                assert_eq!(next_d, prev_d + 1);
                history.push(after);
            } else {
                assert_eq!(after, before);
            }
        }
    }

    let pre_recalc = wb.workbook_canonical_digest_fnv1a();
    wb.recalculate_all();
    assert_eq!(wb.workbook_canonical_digest_fnv1a(), pre_recalc);

    let depth = wb.undo_depth();
    for k in 1..=depth {
        assert!(wb.undo());
        assert_eq!(
            wb.workbook_canonical_digest_fnv1a(),
            history[history.len() - 1 - k]
        );
    }
}
