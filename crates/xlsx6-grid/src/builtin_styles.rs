use crate::locale::GridLocaleId;
use crate::style::{
    BorderEdge, BorderKind, BorderSpec, ColorSpec, FillSpec, FontSpec, HAlign, Style, VAlign,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinNumFmtCategory {
    General,
    Integer,
    FixedDecimal,
    Grouped,
    Currency,
    Accounting,
    Percentage,
    Fraction,
    Scientific,
    Date,
    Time,
    DateTime,
    ElapsedTime,
    Text,
}

#[derive(Debug, Clone, Copy)]
pub struct BuiltinNumFmtEntry {
    pub id: u16,
    pub canonical_code: &'static str,
    pub category: BuiltinNumFmtCategory,
}

pub static ECMA376_BUILTIN_NUM_FMTS: &[BuiltinNumFmtEntry] = &[
    BuiltinNumFmtEntry {
        id: 0,
        canonical_code: "General",
        category: BuiltinNumFmtCategory::General,
    },
    BuiltinNumFmtEntry {
        id: 1,
        canonical_code: "0",
        category: BuiltinNumFmtCategory::Integer,
    },
    BuiltinNumFmtEntry {
        id: 2,
        canonical_code: "0.00",
        category: BuiltinNumFmtCategory::FixedDecimal,
    },
    BuiltinNumFmtEntry {
        id: 3,
        canonical_code: "#,##0",
        category: BuiltinNumFmtCategory::Grouped,
    },
    BuiltinNumFmtEntry {
        id: 4,
        canonical_code: "#,##0.00",
        category: BuiltinNumFmtCategory::Grouped,
    },
    BuiltinNumFmtEntry {
        id: 5,
        canonical_code: "$#,##0_);($#,##0)",
        category: BuiltinNumFmtCategory::Currency,
    },
    BuiltinNumFmtEntry {
        id: 6,
        canonical_code: "$#,##0_);[Red]($#,##0)",
        category: BuiltinNumFmtCategory::Currency,
    },
    BuiltinNumFmtEntry {
        id: 7,
        canonical_code: "$#,##0.00_);($#,##0.00)",
        category: BuiltinNumFmtCategory::Currency,
    },
    BuiltinNumFmtEntry {
        id: 8,
        canonical_code: "$#,##0.00_);[Red]($#,##0.00)",
        category: BuiltinNumFmtCategory::Currency,
    },
    BuiltinNumFmtEntry {
        id: 9,
        canonical_code: "0%",
        category: BuiltinNumFmtCategory::Percentage,
    },
    BuiltinNumFmtEntry {
        id: 10,
        canonical_code: "0.00%",
        category: BuiltinNumFmtCategory::Percentage,
    },
    BuiltinNumFmtEntry {
        id: 11,
        canonical_code: "0.00E+00",
        category: BuiltinNumFmtCategory::Scientific,
    },
    BuiltinNumFmtEntry {
        id: 12,
        canonical_code: "# ?/?",
        category: BuiltinNumFmtCategory::Fraction,
    },
    BuiltinNumFmtEntry {
        id: 13,
        canonical_code: "# ??/??",
        category: BuiltinNumFmtCategory::Fraction,
    },
    BuiltinNumFmtEntry {
        id: 14,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 15,
        canonical_code: "d-mmm-yy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 16,
        canonical_code: "d-mmm",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 17,
        canonical_code: "mmm-yy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 18,
        canonical_code: "h:mm AM/PM",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 19,
        canonical_code: "h:mm:ss AM/PM",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 20,
        canonical_code: "h:mm",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 21,
        canonical_code: "h:mm:ss",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 22,
        canonical_code: "m/d/yyyy h:mm",
        category: BuiltinNumFmtCategory::DateTime,
    },
    BuiltinNumFmtEntry {
        id: 27,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 28,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 29,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 30,
        canonical_code: "m/d/yy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 31,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 32,
        canonical_code: "h:mm",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 33,
        canonical_code: "h:mm:ss",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 34,
        canonical_code: "h:mm",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 35,
        canonical_code: "h:mm:ss",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 36,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 37,
        canonical_code: "#,##0_);(#,##0)",
        category: BuiltinNumFmtCategory::Grouped,
    },
    BuiltinNumFmtEntry {
        id: 38,
        canonical_code: "#,##0_);[Red](#,##0)",
        category: BuiltinNumFmtCategory::Grouped,
    },
    BuiltinNumFmtEntry {
        id: 39,
        canonical_code: "#,##0.00_);(#,##0.00)",
        category: BuiltinNumFmtCategory::Grouped,
    },
    BuiltinNumFmtEntry {
        id: 40,
        canonical_code: "#,##0.00_);[Red](#,##0.00)",
        category: BuiltinNumFmtCategory::Grouped,
    },
    BuiltinNumFmtEntry {
        id: 41,
        canonical_code: "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
        category: BuiltinNumFmtCategory::Accounting,
    },
    BuiltinNumFmtEntry {
        id: 42,
        canonical_code: "_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)",
        category: BuiltinNumFmtCategory::Accounting,
    },
    BuiltinNumFmtEntry {
        id: 43,
        canonical_code: "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
        category: BuiltinNumFmtCategory::Accounting,
    },
    BuiltinNumFmtEntry {
        id: 44,
        canonical_code: "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
        category: BuiltinNumFmtCategory::Accounting,
    },
    BuiltinNumFmtEntry {
        id: 45,
        canonical_code: "mm:ss",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 46,
        canonical_code: "[h]:mm:ss",
        category: BuiltinNumFmtCategory::ElapsedTime,
    },
    BuiltinNumFmtEntry {
        id: 47,
        canonical_code: "mm:ss.0",
        category: BuiltinNumFmtCategory::Time,
    },
    BuiltinNumFmtEntry {
        id: 48,
        canonical_code: "##0.0E+0",
        category: BuiltinNumFmtCategory::Scientific,
    },
    BuiltinNumFmtEntry {
        id: 49,
        canonical_code: "@",
        category: BuiltinNumFmtCategory::Text,
    },
    BuiltinNumFmtEntry {
        id: 50,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 51,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 52,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 53,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 54,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 55,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 56,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 57,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
    BuiltinNumFmtEntry {
        id: 58,
        canonical_code: "m/d/yyyy",
        category: BuiltinNumFmtCategory::Date,
    },
];

pub fn lookup_builtin_num_fmt_code(id: u16) -> Option<&'static str> {
    if id == 14 {
        return Some("yyyy-mm-dd");
    }
    ECMA376_BUILTIN_NUM_FMTS
        .iter()
        .find(|e| e.id == id)
        .map(|e| e.canonical_code)
}

pub fn lookup_builtin_num_fmt_code_localized(
    id: u16,
    locale: GridLocaleId,
) -> Option<&'static str> {
    locale.builtin_num_fmt(id)
}

pub fn lookup_builtin_num_fmt_id(code: &str) -> Option<u16> {
    if code == "yyyy-mm-dd" {
        return Some(14);
    }
    for entry in ECMA376_BUILTIN_NUM_FMTS {
        if entry.canonical_code == code {
            return Some(entry.id);
        }
    }
    None
}

pub fn is_date_or_time_builtin_id(id: u16) -> bool {
    matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58)
}

#[derive(Debug, Clone)]
pub struct BuiltinNamedCellStyle {
    pub builtin_id: u16,
    pub name: &'static str,
    pub category: &'static str,
    pub style: Style,
}

pub fn all_builtin_named_cell_styles(default_font_name: &str) -> Vec<BuiltinNamedCellStyle> {
    let base_font = |size_half_pt: u16, bold: bool, italic: bool, color: ColorSpec| FontSpec {
        name: default_font_name.to_owned(),
        size_half_pt,
        bold,
        italic,
        underline: false,
        strike: false,
        color,
    };
    let mk_edge = |kind: BorderKind, color: ColorSpec| BorderEdge {
        kind: Some(kind),
        color,
    };
    let no_border = BorderSpec::default();
    let thin_box = |c: ColorSpec| BorderSpec {
        left: mk_edge(BorderKind::Thin, c),
        right: mk_edge(BorderKind::Thin, c),
        top: mk_edge(BorderKind::Thin, c),
        bottom: mk_edge(BorderKind::Thin, c),
    };

    let mut out = vec![
        BuiltinNamedCellStyle {
            builtin_id: 0,
            name: "Normal",
            category: "Good, Bad and Neutral",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 3,
            name: "Comma",
            category: "Number Format",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: Some("_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)".to_owned()),
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 4,
            name: "Currency",
            category: "Number Format",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: Some("_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)".to_owned()),
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 5,
            name: "Percent",
            category: "Number Format",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: Some("0%".to_owned()),
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 6,
            name: "Comma [0]",
            category: "Number Format",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: Some("_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)".to_owned()),
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 7,
            name: "Currency [0]",
            category: "Number Format",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: Some("_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)".to_owned()),
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 11,
            name: "Warning Text",
            category: "Data and Model",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFFFF_0000)),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 15,
            name: "Title",
            category: "Titles and Headings",
            style: Style {
                font: base_font(
                    36,
                    true,
                    false,
                    ColorSpec::Theme {
                        index: 3,
                        tint_bp: 0,
                    },
                ),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 16,
            name: "Heading 1",
            category: "Titles and Headings",
            style: Style {
                font: base_font(
                    30,
                    true,
                    false,
                    ColorSpec::Theme {
                        index: 3,
                        tint_bp: 0,
                    },
                ),
                fill: FillSpec::None,
                border: BorderSpec {
                    bottom: mk_edge(
                        BorderKind::Thick,
                        ColorSpec::Theme {
                            index: 4,
                            tint_bp: 0,
                        },
                    ),
                    ..no_border
                },
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 17,
            name: "Heading 2",
            category: "Titles and Headings",
            style: Style {
                font: base_font(
                    26,
                    true,
                    false,
                    ColorSpec::Theme {
                        index: 3,
                        tint_bp: 0,
                    },
                ),
                fill: FillSpec::None,
                border: BorderSpec {
                    bottom: mk_edge(
                        BorderKind::Thick,
                        ColorSpec::Theme {
                            index: 4,
                            tint_bp: 4999,
                        },
                    ),
                    ..no_border
                },
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 18,
            name: "Heading 3",
            category: "Titles and Headings",
            style: Style {
                font: base_font(
                    22,
                    true,
                    false,
                    ColorSpec::Theme {
                        index: 3,
                        tint_bp: 0,
                    },
                ),
                fill: FillSpec::None,
                border: BorderSpec {
                    bottom: mk_edge(
                        BorderKind::Medium,
                        ColorSpec::Theme {
                            index: 4,
                            tint_bp: 3999,
                        },
                    ),
                    ..no_border
                },
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 19,
            name: "Heading 4",
            category: "Titles and Headings",
            style: Style {
                font: base_font(
                    22,
                    true,
                    false,
                    ColorSpec::Theme {
                        index: 3,
                        tint_bp: 0,
                    },
                ),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 20,
            name: "Input",
            category: "Data and Model",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFF3F_3F76)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFFF_CC99)),
                border: thin_box(ColorSpec::Argb(0xFF7F_7F7F)),
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 21,
            name: "Output",
            category: "Data and Model",
            style: Style {
                font: base_font(22, true, false, ColorSpec::Argb(0xFF3F_3F3F)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFF2_F2F2)),
                border: thin_box(ColorSpec::Argb(0xFF3F_3F3F)),
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 22,
            name: "Calculation",
            category: "Data and Model",
            style: Style {
                font: base_font(22, true, false, ColorSpec::Argb(0xFFFA_7D00)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFF2_F2F2)),
                border: thin_box(ColorSpec::Argb(0xFF7F_7F7F)),
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 23,
            name: "Check Cell",
            category: "Data and Model",
            style: Style {
                font: base_font(22, true, false, ColorSpec::Argb(0xFFFF_FFFF)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFA5_A5A5)),
                border: BorderSpec {
                    left: mk_edge(BorderKind::Double, ColorSpec::Argb(0xFF3F_3F3F)),
                    right: mk_edge(BorderKind::Double, ColorSpec::Argb(0xFF3F_3F3F)),
                    top: mk_edge(BorderKind::Double, ColorSpec::Argb(0xFF3F_3F3F)),
                    bottom: mk_edge(BorderKind::Double, ColorSpec::Argb(0xFF3F_3F3F)),
                },
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 24,
            name: "Linked Cell",
            category: "Data and Model",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFFFA_7D00)),
                fill: FillSpec::None,
                border: BorderSpec {
                    bottom: mk_edge(BorderKind::Double, ColorSpec::Argb(0xFFFF_8001)),
                    ..no_border
                },
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 25,
            name: "Total",
            category: "Titles and Headings",
            style: Style {
                font: base_font(22, true, false, ColorSpec::Auto),
                fill: FillSpec::None,
                border: BorderSpec {
                    top: mk_edge(
                        BorderKind::Thin,
                        ColorSpec::Theme {
                            index: 4,
                            tint_bp: 0,
                        },
                    ),
                    bottom: mk_edge(
                        BorderKind::Double,
                        ColorSpec::Theme {
                            index: 4,
                            tint_bp: 0,
                        },
                    ),
                    ..no_border
                },
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 26,
            name: "Good",
            category: "Good, Bad and Neutral",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFF00_6100)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFC6_EFCE)),
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 27,
            name: "Bad",
            category: "Good, Bad and Neutral",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFF9C_0006)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFFF_C7CE)),
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 28,
            name: "Neutral",
            category: "Good, Bad and Neutral",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFF9C_6500)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFFF_EB9C)),
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 10,
            name: "Note",
            category: "Data and Model",
            style: Style {
                font: base_font(22, false, false, ColorSpec::Argb(0xFF33_3333)),
                fill: FillSpec::Solid(ColorSpec::Argb(0xFFFF_FFCC)),
                border: thin_box(ColorSpec::Argb(0xFFB2_B2B2)),
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
        BuiltinNamedCellStyle {
            builtin_id: 53,
            name: "Explanatory...",
            category: "Data and Model",
            style: Style {
                font: base_font(22, false, true, ColorSpec::Argb(0xFF7F_7F7F)),
                fill: FillSpec::None,
                border: no_border,
                num_fmt: None,
                h_align: HAlign::General,
                v_align: VAlign::Bottom,
                wrap_text: false,
                indent: 0,
            },
        },
    ];

    let accent_defs: [(u8, u16, &[&str; 4]); 6] = [
        (
            4,
            29,
            &["Accent1", "20% - Accent1", "40% - Accent1", "60% - Accent1"],
        ),
        (
            5,
            33,
            &["Accent2", "20% - Accent2", "40% - Accent2", "60% - Accent2"],
        ),
        (
            6,
            37,
            &["Accent3", "20% - Accent3", "40% - Accent3", "60% - Accent3"],
        ),
        (
            7,
            41,
            &["Accent4", "20% - Accent4", "40% - Accent4", "60% - Accent4"],
        ),
        (
            8,
            45,
            &["Accent5", "20% - Accent5", "40% - Accent5", "60% - Accent5"],
        ),
        (
            9,
            49,
            &["Accent6", "20% - Accent6", "40% - Accent6", "60% - Accent6"],
        ),
    ];

    let fill_tints: [i16; 4] = [0, 7999, 5999, 3999];
    for (theme_idx, base_bid, names) in accent_defs {
        for step in 0..4usize {
            let fg_color = if step == 0 || step == 3 {
                ColorSpec::Theme {
                    index: 0,
                    tint_bp: 0,
                }
            } else {
                ColorSpec::Theme {
                    index: 1,
                    tint_bp: 0,
                }
            };
            out.push(BuiltinNamedCellStyle {
                builtin_id: base_bid + (step as u16),
                name: names[step],
                category: "Themed Cell Styles",
                style: Style {
                    font: base_font(22, false, false, fg_color),
                    fill: FillSpec::Solid(ColorSpec::Theme {
                        index: theme_idx,
                        tint_bp: fill_tints[step],
                    }),
                    border: no_border,
                    num_fmt: None,
                    h_align: HAlign::General,
                    v_align: VAlign::Bottom,
                    wrap_text: false,
                    indent: 0,
                },
            });
        }
    }
    out
}

pub fn resolve_builtin_named_cell_style(
    name: &str,
    default_font_name: &str,
) -> Option<BuiltinNamedCellStyle> {
    all_builtin_named_cell_styles(default_font_name)
        .into_iter()
        .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
}
