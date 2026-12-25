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

use xlsx6::WorkbookRenderExt;
use xlsx6::{
    decode_png_to_rgba, encode_rgba_to_png, quantize_col_width_px, quantize_row_height_px,
    rasterize_pixel_canvas_scene, resolve_shared_border_winner, CellNote, ClipRect,
    PixelBorderStyle, PixelCanvasConfig, RgbaFrameBuffer, WorkbookEngine,
};
use xlsx6_grid::{BorderKind, CellAddr, CellRect, HAlign, Style};

#[test]
fn pure_rust_png_codec_roundtrips_rgba_losslessly_with_crc_and_adler32() {
    let mut fb = RgbaFrameBuffer::new(97, 53, 0xFFF8_FAFC);
    let clip = ClipRect::full(97, 53);
    fb.fill_rect_clipped(8, 6, 40, 22, 0xFF1F_497D, clip);
    fb.fill_rect_clipped(20, 12, 35, 25, 0x8025_63EB, clip);
    fb.stroke_rect_inside_clipped(4, 4, 88, 44, 2, 0xFFDC_2626, clip);

    let png = fb.to_png_bytes();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);

    let decoded = RgbaFrameBuffer::from_png_bytes(&png).expect("pure-Rust PNG decode succeeds");
    let diff = fb.compare_exact(&decoded);
    assert!(diff.is_pixel_exact(), "PNG roundtrip diff: {:?}", diff);

    // Corrupting 1 byte in IDAT must fail CRC check
    let mut corrupted = png.clone();
    let last_idat_byte = corrupted.len() - 18;
    corrupted[last_idat_byte] ^= 0x01;
    assert!(decode_png_to_rgba(&corrupted).is_err());

    let raw_direct = encode_rgba_to_png(fb.width, fb.height, &fb.pixels);
    assert_eq!(png, raw_direct);
}

#[test]
fn ecma376_integer_pixel_quantization_and_dpi_scaling_invariants() {
    // Standard 8.43 chars @ MDW=7 -> 64 px at 1x, 128 px at 2x Retina
    assert_eq!(quantize_col_width_px(8.43, 1), 64);
    assert_eq!(quantize_col_width_px(8.43, 2), 128);
    assert_eq!(quantize_col_width_px(0.0, 1), 0);

    // Standard 15.0 pt @ 96 DPI -> 20 px at 1x, 40 px at 2x Retina
    assert_eq!(quantize_row_height_px(15.0, 1), 20);
    assert_eq!(quantize_row_height_px(15.0, 2), 40);
    assert_eq!(quantize_row_height_px(24.0, 1), 32);
    assert_eq!(quantize_row_height_px(0.0, 2), 0);
}

#[test]
fn shared_border_conflict_precedence_and_luminance_tiebreak() {
    // Weight/style precedence: Double > Thick > Medium > Dashed > Dotted > Thin
    let thin = Some((PixelBorderStyle::Thin, 0xFF00_0000));
    let dotted = Some((PixelBorderStyle::Dotted, 0xFF64_748B));
    let dashed = Some((PixelBorderStyle::Dashed, 0xFF64_748B));
    let medium = Some((PixelBorderStyle::Medium, 0xFF1F_497D));
    let thick = Some((PixelBorderStyle::Thick, 0xFF33_4155));
    let double = Some((PixelBorderStyle::Double, 0xFF99_1B1B));

    assert_eq!(resolve_shared_border_winner(thin, dotted), dotted);
    assert_eq!(resolve_shared_border_winner(dotted, dashed), dashed);
    assert_eq!(resolve_shared_border_winner(dashed, medium), medium);
    assert_eq!(resolve_shared_border_winner(medium, thick), thick);
    assert_eq!(resolve_shared_border_winner(thick, double), double);

    // Equal style tie-breaker selects darker (lower luminance) edge deterministically
    let light_thin = Some((PixelBorderStyle::Thin, 0xFFCB_D5E1));
    let dark_thin = Some((PixelBorderStyle::Thin, 0xFF0F_172A));
    assert_eq!(
        resolve_shared_border_winner(light_thin, dark_thin),
        dark_thin
    );
    assert_eq!(
        resolve_shared_border_winner(dark_thin, light_thin),
        dark_thin
    );
}

#[test]
fn double_border_renders_two_crisp_parallel_rails_with_center_gap() {
    let mut wb = WorkbookEngine::new("Sheet1");
    let st =
        Style::new().border_top_bottom(BorderKind::None, "#000000", BorderKind::Double, "#1F497D");
    wb.sheet_mut("Sheet1")
        .unwrap()
        .put("B2", "Total")
        .unwrap()
        .style_range("B2:C2", &st)
        .unwrap();

    let cfg = PixelCanvasConfig {
        dpi_scale: 1,
        show_headers: false,
        ..PixelCanvasConfig::default()
    };
    let rect = CellRect::new(1, 1, 4, 4).unwrap();
    let scene = wb.build_pixel_canvas_scene("Sheet1", rect, cfg).unwrap();
    let fb = rasterize_pixel_canvas_scene(&scene);

    // Row 1 height = 20, Row 2 height = 20 -> bottom edge of B2 is at y = 39; double rails at y=38 and y=40, gap at y=39
    let sample_x = 80u32;
    assert_eq!(fb.get_rgba(sample_x, 38), [0x1F, 0x49, 0x7D, 0xFF]);
    assert_eq!(fb.get_rgba(sample_x, 39), [0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(fb.get_rgba(sample_x, 40), [0x1F, 0x49, 0x7D, 0xFF]);
}

#[test]
fn sibling_text_overflow_left_center_right_and_numeric_hash_overflow() {
    let mut wb = WorkbookEngine::new("Overflow");
    wb.sheet_mut("Overflow")
        .unwrap()
        .col_widths(&[("A", 4.0), ("B", 6.0), ("C", 6.0), ("D", 6.0)])
        .unwrap()
        // Row 1: Left-aligned long text in B1 spills across empty C1, stops before non-empty D1
        .put("B1", "LONG_LEFT_OVERFLOW_TEXT")
        .unwrap()
        .put("D1", "STOP")
        .unwrap()
        // Row 2: Right-aligned long text in C2 spills leftward into empty B2
        .put("C2", "RIGHT_SPILL_HEADER")
        .unwrap()
        .style_range("C2:C2", &Style::new().align_h(HAlign::Right))
        .unwrap()
        // Row 3: Center-aligned text in C3 spills symmetrically into empty B3 and D3
        .put("C3", "CENTER_SYMMETRIC_BANNER")
        .unwrap()
        .style_range("C3:C3", &Style::new().align_h(HAlign::Center))
        .unwrap()
        // Row 4: Narrow numeric cell A4 renders ##### hash overflow
        .put("A4", 123456789.42)
        .unwrap()
        .style_range("A4:A4", &Style::new().num_fmt("$#,##0.00"))
        .unwrap();

    let rect = CellRect::new(1, 1, 4, 4).unwrap();
    let scene = wb
        .build_pixel_canvas_scene("Overflow", rect, PixelCanvasConfig::default())
        .unwrap();

    let b1 = scene
        .cells
        .iter()
        .find(|c| c.row == 1 && c.col == 2)
        .unwrap();
    let c1_end = scene.cols[2].start_px + scene.cols[2].size_px;
    assert_eq!(b1.clip_x, b1.x);
    assert_eq!(
        b1.clip_x + b1.clip_width,
        c1_end,
        "B1 overflow must include empty C1 and stop cleanly at D1"
    );

    let c2 = scene
        .cells
        .iter()
        .find(|c| c.row == 2 && c.col == 3)
        .unwrap();
    assert!(
        c2.clip_x < c2.x,
        "Right-aligned C2 must spill leftward into empty B2"
    );

    let c3 = scene
        .cells
        .iter()
        .find(|c| c.row == 3 && c.col == 3)
        .unwrap();
    assert!(c3.clip_x < c3.x && c3.clip_x + c3.clip_width > c3.x + c3.width);

    let a4 = scene
        .cells
        .iter()
        .find(|c| c.row == 4 && c.col == 1)
        .unwrap();
    assert!(
        a4.text_lines[0].chars().all(|ch| ch == '#'),
        "narrow numeric cell must render ##### overflow, got {:?}",
        a4.text_lines
    );
}

#[test]
fn frozen_panes_scroll_offset_selection_ring_and_note_triangle_pixels() {
    let mut wb = WorkbookEngine::new("Frozen");
    for r in 1..=12u32 {
        for c in 1..=6u16 {
            let coord = format!("{}{}", xlsx6_grid::col_to_letters(c), r);
            wb.sheet_mut("Frozen")
                .unwrap()
                .put(coord.as_str(), format!("R{}C{}", r, c))
                .unwrap();
        }
    }
    wb.freeze_rows_and_cols("Frozen", 1, 1).unwrap();
    wb.set_cell_note("Frozen", "B5", CellNote::plain("Auditor", "Check variance"))
        .unwrap();

    let sel_rect = CellRect::new(5, 2, 7, 3).unwrap();
    let cfg = PixelCanvasConfig {
        dpi_scale: 2,
        show_headers: true,
        active_selection: Some((CellAddr { row: 5, col: 2 }, sel_rect)),
        scroll_row_offset: 3,
        scroll_col_offset: 0,
        ..PixelCanvasConfig::default()
    };
    let scene = wb
        .build_pixel_canvas_scene("Frozen", CellRect::new(1, 1, 10, 5).unwrap(), cfg)
        .unwrap();

    // Row 1 is frozen, then scroll_row_offset=3 skips rows 2..4 so second visible row is row 5!
    assert_eq!(scene.rows[0].index, 1);
    assert_eq!(scene.rows[1].index, 5);
    assert!(scene.freeze_x.is_some() && scene.freeze_y.is_some());

    let fb = rasterize_pixel_canvas_scene(&scene);
    // Verify freeze divider bar pixel at 2x Retina
    let fx = scene.freeze_x.unwrap() as u32;
    let fy = scene.freeze_y.unwrap() as u32;
    assert_eq!(
        fb.get_rgba(fx, (scene.origin_y as u32) + 10),
        [0x64, 0x74, 0x8B, 0xFF]
    );
    assert_eq!(
        fb.get_rgba((scene.origin_x as u32) + 10, fy),
        [0x64, 0x74, 0x8B, 0xFF]
    );

    // Verify red note indicator triangle at top-right of B5
    let b5 = scene
        .cells
        .iter()
        .find(|c| c.row == 5 && c.col == 2)
        .unwrap();
    assert!(b5.has_note);
    assert_eq!(
        fb.get_rgba((b5.x + b5.width - 2) as u32, (b5.y + 1) as u32),
        [0xDC, 0x26, 0x26, 0xFF]
    );

    // Active anchor cell B5 interior background stays untinted white, whereas non-anchor B6 interior gets selection tint
    let b6 = scene
        .cells
        .iter()
        .find(|c| c.row == 6 && c.col == 2)
        .unwrap();
    assert_eq!(
        fb.get_rgba((b5.x + b5.width - 14) as u32, (b5.y + b5.height - 6) as u32),
        [0xFF, 0xFF, 0xFF, 0xFF]
    );
    assert_ne!(
        fb.get_rgba((b6.x + b6.width - 14) as u32, (b6.y + b6.height - 6) as u32),
        [0xFF, 0xFF, 0xFF, 0xFF]
    );
}

#[test]
fn cleanroom_cf_and_filters_workbooks_render_deterministically_at_1x_and_2x() {
    use xlsx6_grid::{
        AutoFilterSpec, CfRule, CfRuleKind, Cfvo, ColorSpec, ConditionalFormattingBlock,
        DataBarSpec, DiscreteFilters, FilterColumnPredicate, FilterColumnSpec, IconSetKind,
        IconSetSpec, Sqref,
    };

    let mut wb_cf = WorkbookEngine::new("Sheet1");
    for (i, v) in [-10.0, 5.0, 15.0, 30.0].iter().enumerate() {
        wb_cf
            .set("Sheet1", format!("A{}", i + 1).as_str(), *v)
            .unwrap();
        wb_cf
            .set("Sheet1", format!("B{}", i + 1).as_str(), (*v) + 20.0)
            .unwrap();
    }
    let blk_db = ConditionalFormattingBlock::new(
        Sqref::single(CellRect::from_a1_range("A1:A4").unwrap()),
        vec![CfRule::new(
            1,
            CfRuleKind::DataBar(DataBarSpec::new(
                Cfvo::num("-15"),
                Cfvo::num("35"),
                ColorSpec::Argb(0xFF25_63EB),
            )),
            None,
        )],
    );
    wb_cf.add_conditional_formatting("Sheet1", blk_db).unwrap();

    let blk_ic = ConditionalFormattingBlock::new(
        Sqref::single(CellRect::from_a1_range("B1:B4").unwrap()),
        vec![CfRule::new(
            2,
            CfRuleKind::IconSet(IconSetSpec::default_for(IconSetKind::Arrows3)),
            None,
        )],
    );
    wb_cf.add_conditional_formatting("Sheet1", blk_ic).unwrap();

    let rect_cf = CellRect::new(1, 1, 6, 4).unwrap();
    let scene_cf = wb_cf
        .build_pixel_canvas_scene("Sheet1", rect_cf, PixelCanvasConfig::default())
        .unwrap();
    assert!(scene_cf.cells.iter().any(|c| c.data_bar.is_some()));
    assert!(scene_cf.cells.iter().any(|c| c.icon.is_some()));

    let fb_1x = wb_cf
        .render_viewport_to_rgba("Sheet1", rect_cf, PixelCanvasConfig::default())
        .unwrap();
    let fb_1x_b = wb_cf
        .render_viewport_to_rgba("Sheet1", rect_cf, PixelCanvasConfig::default())
        .unwrap();
    assert!(fb_1x.compare_exact(&fb_1x_b).is_pixel_exact());

    let mut wb_flt = WorkbookEngine::new("Sheet1");
    wb_flt.set("Sheet1", "A1", "Status").unwrap();
    wb_flt.set("Sheet1", "A2", "OPEN").unwrap();
    wb_flt.set("Sheet1", "A3", "CLOSED").unwrap();
    wb_flt.set("Sheet1", "A4", "OPEN").unwrap();
    let mut af = AutoFilterSpec::new(CellRect::from_a1_range("A1:A4").unwrap());
    af.columns.push(FilterColumnSpec::new(
        0,
        FilterColumnPredicate::Values(DiscreteFilters {
            blank: false,
            values: vec!["OPEN".to_owned()],
            date_groups: Vec::new(),
        }),
    ));
    wb_flt.set_auto_filter("Sheet1", af).unwrap();
    let fb_2x = wb_flt
        .render_viewport_to_rgba(
            "Sheet1",
            CellRect::new(1, 1, 4, 3).unwrap(),
            PixelCanvasConfig {
                dpi_scale: 2,
                ..PixelCanvasConfig::default()
            },
        )
        .unwrap();
    assert_eq!(fb_2x.width, (46 + 64 * 3) * 2);
}
