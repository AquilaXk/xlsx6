use crate::bitgrid::TableSpec;
use crate::cf::{
    apply_single_dxf, DxfBorderOverride, DxfCascadeMask, DxfEdgeOverride, DxfFillOverride,
    DxfFontOverride, DxfSpec,
};
use crate::coord::CellAddr;
use crate::style::{BorderKind, ColorSpec, Style, ThemePalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableStyleCategory {
    Light,
    Medium,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableStyleElementKind {
    WholeTable,
    HeaderRow,
    TotalRow,
    FirstColumn,
    LastColumn,
    FirstRowStripe,
    SecondRowStripe,
    FirstColumnStripe,
    SecondColumnStripe,
    FirstHeaderCell,
    LastHeaderCell,
    FirstTotalCell,
    LastTotalCell,
    FirstSubtotalColumn,
    SecondSubtotalColumn,
    ThirdSubtotalColumn,
    FirstSubtotalRow,
    SecondSubtotalRow,
    ThirdSubtotalRow,
    BlankRow,
    PageFieldLabels,
    PageFieldValues,
}

impl TableStyleElementKind {
    pub fn ooxml_type_name(self) -> &'static str {
        match self {
            TableStyleElementKind::WholeTable => "wholeTable",
            TableStyleElementKind::HeaderRow => "headerRow",
            TableStyleElementKind::TotalRow => "totalRow",
            TableStyleElementKind::FirstColumn => "firstColumn",
            TableStyleElementKind::LastColumn => "lastColumn",
            TableStyleElementKind::FirstRowStripe => "firstRowStripe",
            TableStyleElementKind::SecondRowStripe => "secondRowStripe",
            TableStyleElementKind::FirstColumnStripe => "firstColumnStripe",
            TableStyleElementKind::SecondColumnStripe => "secondColumnStripe",
            TableStyleElementKind::FirstHeaderCell => "firstHeaderCell",
            TableStyleElementKind::LastHeaderCell => "lastHeaderCell",
            TableStyleElementKind::FirstTotalCell => "firstTotalCell",
            TableStyleElementKind::LastTotalCell => "lastTotalCell",
            TableStyleElementKind::FirstSubtotalColumn => "firstSubtotalColumn",
            TableStyleElementKind::SecondSubtotalColumn => "secondSubtotalColumn",
            TableStyleElementKind::ThirdSubtotalColumn => "thirdSubtotalColumn",
            TableStyleElementKind::FirstSubtotalRow => "firstSubtotalRow",
            TableStyleElementKind::SecondSubtotalRow => "secondSubtotalRow",
            TableStyleElementKind::ThirdSubtotalRow => "thirdSubtotalRow",
            TableStyleElementKind::BlankRow => "blankRow",
            TableStyleElementKind::PageFieldLabels => "pageFieldLabels",
            TableStyleElementKind::PageFieldValues => "pageFieldValues",
        }
    }

    pub fn from_ooxml_type_name(s: &str) -> Option<Self> {
        match s.trim() {
            "wholeTable" => Some(TableStyleElementKind::WholeTable),
            "headerRow" => Some(TableStyleElementKind::HeaderRow),
            "totalRow" => Some(TableStyleElementKind::TotalRow),
            "firstColumn" => Some(TableStyleElementKind::FirstColumn),
            "lastColumn" => Some(TableStyleElementKind::LastColumn),
            "firstRowStripe" => Some(TableStyleElementKind::FirstRowStripe),
            "secondRowStripe" => Some(TableStyleElementKind::SecondRowStripe),
            "firstColumnStripe" => Some(TableStyleElementKind::FirstColumnStripe),
            "secondColumnStripe" => Some(TableStyleElementKind::SecondColumnStripe),
            "firstHeaderCell" => Some(TableStyleElementKind::FirstHeaderCell),
            "lastHeaderCell" => Some(TableStyleElementKind::LastHeaderCell),
            "firstTotalCell" => Some(TableStyleElementKind::FirstTotalCell),
            "lastTotalCell" => Some(TableStyleElementKind::LastTotalCell),
            "firstSubtotalColumn" => Some(TableStyleElementKind::FirstSubtotalColumn),
            "secondSubtotalColumn" => Some(TableStyleElementKind::SecondSubtotalColumn),
            "thirdSubtotalColumn" => Some(TableStyleElementKind::ThirdSubtotalColumn),
            "firstSubtotalRow" => Some(TableStyleElementKind::FirstSubtotalRow),
            "secondSubtotalRow" => Some(TableStyleElementKind::SecondSubtotalRow),
            "thirdSubtotalRow" => Some(TableStyleElementKind::ThirdSubtotalRow),
            "blankRow" => Some(TableStyleElementKind::BlankRow),
            "pageFieldLabels" => Some(TableStyleElementKind::PageFieldLabels),
            "pageFieldValues" => Some(TableStyleElementKind::PageFieldValues),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableStyleFlags {
    pub show_first_column: bool,
    pub show_last_column: bool,
    pub show_row_stripes: bool,
    pub show_column_stripes: bool,
}

impl Default for TableStyleFlags {
    fn default() -> Self {
        Self {
            show_first_column: false,
            show_last_column: false,
            show_row_stripes: true,
            show_column_stripes: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableStyleElementSpec {
    pub kind: TableStyleElementKind,
    pub stripe_size: u8,
    pub dxf: DxfSpec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinTableStyleDef {
    pub name: &'static str,
    pub is_pivot: bool,
    pub category: TableStyleCategory,
    pub index_in_category: u8,
    pub accent_theme_index: u8,
    pub elements: Vec<TableStyleElementSpec>,
}

impl BuiltinTableStyleDef {
    pub fn element(&self, kind: TableStyleElementKind) -> Option<&TableStyleElementSpec> {
        self.elements.iter().find(|e| e.kind == kind)
    }
}

#[derive(Clone, Copy)]
struct TableStyleRecipe {
    name: &'static str,
    is_pivot: bool,
    category: TableStyleCategory,
    idx: u8,
    theme_idx: u8,
    band: u8,
}

#[inline]
fn th(index: u8, tint_bp: i16) -> ColorSpec {
    ColorSpec::Theme { index, tint_bp }
}

#[inline]
fn edge(kind: BorderKind, color: ColorSpec) -> Option<DxfEdgeOverride> {
    Some(DxfEdgeOverride {
        kind: Some(kind),
        color: Some(color),
    })
}

fn dxf_fill_font_borders(
    bg: Option<ColorSpec>,
    fg: Option<ColorSpec>,
    bold: Option<bool>,
    top: Option<DxfEdgeOverride>,
    bottom: Option<DxfEdgeOverride>,
    left: Option<DxfEdgeOverride>,
    right: Option<DxfEdgeOverride>,
) -> DxfSpec {
    let font = if fg.is_some() || bold.is_some() {
        Some(DxfFontOverride {
            name: None,
            size_half_pt: None,
            bold,
            italic: None,
            underline: None,
            strike: None,
            color: fg,
        })
    } else {
        None
    };
    let fill = bg.map(DxfFillOverride::solid_bg);
    let border = if top.is_some() || bottom.is_some() || left.is_some() || right.is_some() {
        Some(DxfBorderOverride {
            left,
            right,
            top,
            bottom,
        })
    } else {
        None
    };
    DxfSpec {
        font,
        fill,
        border,
        num_fmt: None,
        alignment: None,
    }
}

fn elem(kind: TableStyleElementKind, stripe_size: u8, dxf: DxfSpec) -> TableStyleElementSpec {
    TableStyleElementSpec {
        kind,
        stripe_size,
        dxf,
    }
}

fn materialize_recipe(r: TableStyleRecipe) -> BuiltinTableStyleDef {
    let t = r.theme_idx;
    let mut elements = Vec::with_capacity(12);
    match r.category {
        TableStyleCategory::Light => {
            let (hdr_bg, hdr_fg, hdr_bot, tot_top, stripe_bg, whole_bdr) = match r.band {
                0 => (
                    if r.idx == 1 { Some(th(0, -500)) } else { None },
                    Some(th(t, 0)),
                    edge(BorderKind::Medium, th(t, 0)),
                    edge(BorderKind::Double, th(t, 0)),
                    Some(th(t, 8000)),
                    None,
                ),
                1 => (
                    Some(th(t, 0)),
                    Some(th(0, 0)),
                    edge(BorderKind::Thin, th(t, -2500)),
                    edge(BorderKind::Double, th(t, 0)),
                    Some(th(t, 8500)),
                    edge(BorderKind::Thin, th(t, 4000)),
                ),
                2 => (
                    Some(th(t, 8000)),
                    Some(th(1, 0)),
                    edge(BorderKind::Medium, th(t, -1500)),
                    edge(BorderKind::Double, th(t, -1500)),
                    Some(th(t, 8800)),
                    edge(BorderKind::Thin, th(t, 6000)),
                ),
                _ => (
                    Some(th(t, 7500)),
                    Some(th(t, -5000)),
                    edge(BorderKind::Medium, th(t, 0)),
                    edge(BorderKind::Thin, th(t, 0)),
                    Some(th(t, 9000)),
                    edge(BorderKind::Thin, th(t, 5000)),
                ),
            };
            elements.push(elem(
                TableStyleElementKind::WholeTable,
                1,
                dxf_fill_font_borders(
                    None,
                    Some(th(1, 0)),
                    None,
                    whole_bdr,
                    whole_bdr,
                    whole_bdr,
                    whole_bdr,
                ),
            ));
            elements.push(elem(
                TableStyleElementKind::HeaderRow,
                1,
                dxf_fill_font_borders(hdr_bg, hdr_fg, Some(true), None, hdr_bot, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::TotalRow,
                1,
                dxf_fill_font_borders(
                    None,
                    Some(th(1, 0)),
                    Some(true),
                    tot_top,
                    edge(BorderKind::Thin, th(t, 0)),
                    None,
                    None,
                ),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstRowStripe,
                1,
                dxf_fill_font_borders(stripe_bg, None, None, None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstColumnStripe,
                1,
                dxf_fill_font_borders(stripe_bg, None, None, None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstColumn,
                1,
                dxf_fill_font_borders(None, None, Some(true), None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::LastColumn,
                1,
                dxf_fill_font_borders(None, None, Some(true), None, None, None, None),
            ));
            if r.is_pivot {
                elements.push(elem(
                    TableStyleElementKind::FirstSubtotalRow,
                    1,
                    dxf_fill_font_borders(
                        Some(th(t, 8200)),
                        None,
                        Some(true),
                        edge(BorderKind::Thin, th(t, 3000)),
                        None,
                        None,
                        None,
                    ),
                ));
                elements.push(elem(
                    TableStyleElementKind::PageFieldLabels,
                    1,
                    dxf_fill_font_borders(
                        Some(th(t, 8000)),
                        Some(th(1, 0)),
                        Some(true),
                        None,
                        None,
                        None,
                        None,
                    ),
                ));
                elements.push(elem(
                    TableStyleElementKind::PageFieldValues,
                    1,
                    dxf_fill_font_borders(
                        Some(th(t, 9000)),
                        Some(th(1, 0)),
                        None,
                        None,
                        None,
                        None,
                        None,
                    ),
                ));
            }
        }
        TableStyleCategory::Medium => {
            let bdr = edge(BorderKind::Thin, th(t, 3999));
            let (hdr_bg, hdr_fg, tot_bg, tot_fg, s1_bg, s2_bg, fc_bg) = match r.band {
                0 => (
                    Some(th(t, 0)),
                    Some(th(0, 0)),
                    None,
                    Some(th(1, 0)),
                    Some(th(t, 8000)),
                    None,
                    None,
                ),
                1 => (
                    Some(th(t, 0)),
                    Some(th(0, 0)),
                    Some(th(t, 0)),
                    Some(th(0, 0)),
                    Some(th(t, 6000)),
                    Some(th(t, 8000)),
                    None,
                ),
                2 => (
                    Some(th(t, -2500)),
                    Some(th(0, 0)),
                    Some(th(t, 6000)),
                    Some(th(1, 0)),
                    Some(th(t, 8000)),
                    None,
                    Some(th(t, 6000)),
                ),
                _ => (
                    Some(th(t, 4000)),
                    Some(th(1, 0)),
                    Some(th(t, 6000)),
                    Some(th(1, 0)),
                    Some(th(t, 8000)),
                    Some(th(t, 9000)),
                    Some(th(t, 6000)),
                ),
            };
            elements.push(elem(
                TableStyleElementKind::WholeTable,
                1,
                dxf_fill_font_borders(None, Some(th(1, 0)), None, bdr, bdr, bdr, bdr),
            ));
            elements.push(elem(
                TableStyleElementKind::HeaderRow,
                1,
                dxf_fill_font_borders(
                    hdr_bg,
                    hdr_fg,
                    Some(true),
                    bdr,
                    edge(BorderKind::Medium, th(t, -1000)),
                    bdr,
                    bdr,
                ),
            ));
            elements.push(elem(
                TableStyleElementKind::TotalRow,
                1,
                dxf_fill_font_borders(
                    tot_bg,
                    tot_fg,
                    Some(true),
                    edge(BorderKind::Double, th(t, 0)),
                    bdr,
                    None,
                    None,
                ),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstRowStripe,
                1,
                dxf_fill_font_borders(s1_bg, None, None, None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstColumnStripe,
                1,
                dxf_fill_font_borders(s1_bg, None, None, None, None, None, None),
            ));
            if let Some(s2) = s2_bg {
                elements.push(elem(
                    TableStyleElementKind::SecondRowStripe,
                    1,
                    dxf_fill_font_borders(Some(s2), None, None, None, None, None, None),
                ));
                elements.push(elem(
                    TableStyleElementKind::SecondColumnStripe,
                    1,
                    dxf_fill_font_borders(Some(s2), None, None, None, None, None, None),
                ));
            }
            elements.push(elem(
                TableStyleElementKind::FirstColumn,
                1,
                dxf_fill_font_borders(fc_bg, None, Some(true), None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::LastColumn,
                1,
                dxf_fill_font_borders(fc_bg, None, Some(true), None, None, None, None),
            ));
            if r.is_pivot {
                elements.push(elem(
                    TableStyleElementKind::FirstSubtotalRow,
                    1,
                    dxf_fill_font_borders(
                        Some(th(t, 6500)),
                        None,
                        Some(true),
                        bdr,
                        bdr,
                        None,
                        None,
                    ),
                ));
                elements.push(elem(
                    TableStyleElementKind::FirstSubtotalColumn,
                    1,
                    dxf_fill_font_borders(
                        Some(th(t, 6500)),
                        None,
                        Some(true),
                        None,
                        None,
                        bdr,
                        bdr,
                    ),
                ));
                elements.push(elem(
                    TableStyleElementKind::PageFieldLabels,
                    1,
                    dxf_fill_font_borders(hdr_bg, hdr_fg, Some(true), None, None, None, None),
                ));
                elements.push(elem(
                    TableStyleElementKind::PageFieldValues,
                    1,
                    dxf_fill_font_borders(s1_bg, Some(th(1, 0)), None, None, None, None, None),
                ));
            }
        }
        TableStyleCategory::Dark => {
            let sep = edge(BorderKind::Thin, th(0, 0));
            let (hdr_bg, whole_bg, s1_bg, whole_fg) = match r.band {
                0 => {
                    if t == 1 {
                        (
                            Some(th(1, 0)),
                            Some(th(1, 3500)),
                            Some(th(1, 5000)),
                            Some(th(0, 0)),
                        )
                    } else {
                        (
                            Some(th(t, -5000)),
                            Some(th(t, -2500)),
                            Some(th(t, -1000)),
                            Some(th(0, 0)),
                        )
                    }
                }
                1 => (
                    Some(th(1, 0)),
                    Some(th(t, 6000)),
                    Some(th(t, 8000)),
                    Some(th(1, 0)),
                ),
                2 => (
                    Some(th(t, -4000)),
                    Some(th(t, 4000)),
                    Some(th(t, 7000)),
                    Some(th(1, 0)),
                ),
                _ => (
                    Some(th(t, -5000)),
                    Some(th(t, 2000)),
                    Some(th(t, 5000)),
                    Some(th(0, 0)),
                ),
            };
            elements.push(elem(
                TableStyleElementKind::WholeTable,
                1,
                dxf_fill_font_borders(whole_bg, whole_fg, None, sep, sep, sep, sep),
            ));
            elements.push(elem(
                TableStyleElementKind::HeaderRow,
                1,
                dxf_fill_font_borders(
                    hdr_bg,
                    Some(th(0, 0)),
                    Some(true),
                    None,
                    edge(BorderKind::Medium, th(0, 0)),
                    None,
                    None,
                ),
            ));
            elements.push(elem(
                TableStyleElementKind::TotalRow,
                1,
                dxf_fill_font_borders(
                    hdr_bg,
                    Some(th(0, 0)),
                    Some(true),
                    edge(BorderKind::Double, th(0, 0)),
                    None,
                    None,
                    None,
                ),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstRowStripe,
                1,
                dxf_fill_font_borders(s1_bg, None, None, None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstColumnStripe,
                1,
                dxf_fill_font_borders(s1_bg, None, None, None, None, None, None),
            ));
            elements.push(elem(
                TableStyleElementKind::FirstColumn,
                1,
                dxf_fill_font_borders(hdr_bg, Some(th(0, 0)), Some(true), None, None, None, sep),
            ));
            elements.push(elem(
                TableStyleElementKind::LastColumn,
                1,
                dxf_fill_font_borders(hdr_bg, Some(th(0, 0)), Some(true), None, None, sep, None),
            ));
            if r.is_pivot {
                elements.push(elem(
                    TableStyleElementKind::FirstSubtotalRow,
                    1,
                    dxf_fill_font_borders(hdr_bg, Some(th(0, 0)), Some(true), sep, sep, None, None),
                ));
                elements.push(elem(
                    TableStyleElementKind::PageFieldLabels,
                    1,
                    dxf_fill_font_borders(
                        hdr_bg,
                        Some(th(0, 0)),
                        Some(true),
                        None,
                        None,
                        None,
                        None,
                    ),
                ));
            }
        }
    }
    BuiltinTableStyleDef {
        name: r.name,
        is_pivot: r.is_pivot,
        category: r.category,
        index_in_category: r.idx,
        accent_theme_index: r.theme_idx,
        elements,
    }
}

static BUILTIN_STYLE_RECIPES: &[TableStyleRecipe] = &[
    TableStyleRecipe {
        name: "TableStyleLight1",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 1,
        theme_idx: 1,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight2",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 2,
        theme_idx: 4,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight3",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 3,
        theme_idx: 5,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight4",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 4,
        theme_idx: 6,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight5",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 5,
        theme_idx: 7,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight6",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 6,
        theme_idx: 8,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight7",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 7,
        theme_idx: 9,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleLight8",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 8,
        theme_idx: 1,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight9",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 9,
        theme_idx: 4,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight10",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 10,
        theme_idx: 5,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight11",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 11,
        theme_idx: 6,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight12",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 12,
        theme_idx: 7,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight13",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 13,
        theme_idx: 8,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight14",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 14,
        theme_idx: 9,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleLight15",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 15,
        theme_idx: 1,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleLight16",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 16,
        theme_idx: 4,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleLight17",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 17,
        theme_idx: 5,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleLight18",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 18,
        theme_idx: 6,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleLight19",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 19,
        theme_idx: 7,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleLight20",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 20,
        theme_idx: 8,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleLight21",
        is_pivot: false,
        category: TableStyleCategory::Light,
        idx: 21,
        theme_idx: 9,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium1",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 1,
        theme_idx: 1,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium2",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 2,
        theme_idx: 4,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium3",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 3,
        theme_idx: 5,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium4",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 4,
        theme_idx: 6,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium5",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 5,
        theme_idx: 7,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium6",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 6,
        theme_idx: 8,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium7",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 7,
        theme_idx: 9,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleMedium8",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 8,
        theme_idx: 1,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium9",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 9,
        theme_idx: 4,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium10",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 10,
        theme_idx: 5,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium11",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 11,
        theme_idx: 6,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium12",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 12,
        theme_idx: 7,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium13",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 13,
        theme_idx: 8,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium14",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 14,
        theme_idx: 9,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleMedium15",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 15,
        theme_idx: 1,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium16",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 16,
        theme_idx: 4,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium17",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 17,
        theme_idx: 5,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium18",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 18,
        theme_idx: 6,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium19",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 19,
        theme_idx: 7,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium20",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 20,
        theme_idx: 8,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium21",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 21,
        theme_idx: 9,
        band: 2,
    },
    TableStyleRecipe {
        name: "TableStyleMedium22",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 22,
        theme_idx: 1,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleMedium23",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 23,
        theme_idx: 4,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleMedium24",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 24,
        theme_idx: 5,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleMedium25",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 25,
        theme_idx: 6,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleMedium26",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 26,
        theme_idx: 7,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleMedium27",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 27,
        theme_idx: 8,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleMedium28",
        is_pivot: false,
        category: TableStyleCategory::Medium,
        idx: 28,
        theme_idx: 9,
        band: 3,
    },
    TableStyleRecipe {
        name: "TableStyleDark1",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 1,
        theme_idx: 1,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark2",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 2,
        theme_idx: 4,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark3",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 3,
        theme_idx: 5,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark4",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 4,
        theme_idx: 6,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark5",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 5,
        theme_idx: 7,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark6",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 6,
        theme_idx: 8,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark7",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 7,
        theme_idx: 9,
        band: 0,
    },
    TableStyleRecipe {
        name: "TableStyleDark8",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 8,
        theme_idx: 1,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleDark9",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 9,
        theme_idx: 4,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleDark10",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 10,
        theme_idx: 5,
        band: 1,
    },
    TableStyleRecipe {
        name: "TableStyleDark11",
        is_pivot: false,
        category: TableStyleCategory::Dark,
        idx: 11,
        theme_idx: 6,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight1",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 1,
        theme_idx: 1,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight2",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 2,
        theme_idx: 4,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight3",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 3,
        theme_idx: 5,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight4",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 4,
        theme_idx: 6,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight5",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 5,
        theme_idx: 7,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight6",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 6,
        theme_idx: 8,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight7",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 7,
        theme_idx: 9,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleLight8",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 8,
        theme_idx: 1,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight9",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 9,
        theme_idx: 4,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight10",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 10,
        theme_idx: 5,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight11",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 11,
        theme_idx: 6,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight12",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 12,
        theme_idx: 7,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight13",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 13,
        theme_idx: 8,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight14",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 14,
        theme_idx: 9,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleLight15",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 15,
        theme_idx: 1,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight16",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 16,
        theme_idx: 4,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight17",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 17,
        theme_idx: 5,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight18",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 18,
        theme_idx: 6,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight19",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 19,
        theme_idx: 7,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight20",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 20,
        theme_idx: 8,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight21",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 21,
        theme_idx: 9,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleLight22",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 22,
        theme_idx: 1,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleLight23",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 23,
        theme_idx: 4,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleLight24",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 24,
        theme_idx: 5,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleLight25",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 25,
        theme_idx: 6,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleLight26",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 26,
        theme_idx: 7,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleLight27",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 27,
        theme_idx: 8,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleLight28",
        is_pivot: true,
        category: TableStyleCategory::Light,
        idx: 28,
        theme_idx: 9,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium1",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 1,
        theme_idx: 1,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium2",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 2,
        theme_idx: 4,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium3",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 3,
        theme_idx: 5,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium4",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 4,
        theme_idx: 6,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium5",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 5,
        theme_idx: 7,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium6",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 6,
        theme_idx: 8,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium7",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 7,
        theme_idx: 9,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium8",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 8,
        theme_idx: 1,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium9",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 9,
        theme_idx: 4,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium10",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 10,
        theme_idx: 5,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium11",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 11,
        theme_idx: 6,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium12",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 12,
        theme_idx: 7,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium13",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 13,
        theme_idx: 8,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium14",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 14,
        theme_idx: 9,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium15",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 15,
        theme_idx: 1,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium16",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 16,
        theme_idx: 4,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium17",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 17,
        theme_idx: 5,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium18",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 18,
        theme_idx: 6,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium19",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 19,
        theme_idx: 7,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium20",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 20,
        theme_idx: 8,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium21",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 21,
        theme_idx: 9,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium22",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 22,
        theme_idx: 1,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium23",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 23,
        theme_idx: 4,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium24",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 24,
        theme_idx: 5,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium25",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 25,
        theme_idx: 6,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium26",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 26,
        theme_idx: 7,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium27",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 27,
        theme_idx: 8,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleMedium28",
        is_pivot: true,
        category: TableStyleCategory::Medium,
        idx: 28,
        theme_idx: 9,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark1",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 1,
        theme_idx: 1,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark2",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 2,
        theme_idx: 4,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark3",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 3,
        theme_idx: 5,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark4",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 4,
        theme_idx: 6,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark5",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 5,
        theme_idx: 7,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark6",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 6,
        theme_idx: 8,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark7",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 7,
        theme_idx: 9,
        band: 0,
    },
    TableStyleRecipe {
        name: "PivotStyleDark8",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 8,
        theme_idx: 1,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark9",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 9,
        theme_idx: 4,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark10",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 10,
        theme_idx: 5,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark11",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 11,
        theme_idx: 6,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark12",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 12,
        theme_idx: 7,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark13",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 13,
        theme_idx: 8,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark14",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 14,
        theme_idx: 9,
        band: 1,
    },
    TableStyleRecipe {
        name: "PivotStyleDark15",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 15,
        theme_idx: 1,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark16",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 16,
        theme_idx: 4,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark17",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 17,
        theme_idx: 5,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark18",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 18,
        theme_idx: 6,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark19",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 19,
        theme_idx: 7,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark20",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 20,
        theme_idx: 8,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark21",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 21,
        theme_idx: 9,
        band: 2,
    },
    TableStyleRecipe {
        name: "PivotStyleDark22",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 22,
        theme_idx: 1,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark23",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 23,
        theme_idx: 4,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark24",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 24,
        theme_idx: 5,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark25",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 25,
        theme_idx: 6,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark26",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 26,
        theme_idx: 7,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark27",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 27,
        theme_idx: 8,
        band: 3,
    },
    TableStyleRecipe {
        name: "PivotStyleDark28",
        is_pivot: true,
        category: TableStyleCategory::Dark,
        idx: 28,
        theme_idx: 9,
        band: 3,
    },
];

pub fn all_builtin_table_styles() -> Vec<BuiltinTableStyleDef> {
    BUILTIN_STYLE_RECIPES
        .iter()
        .filter(|r| !r.is_pivot)
        .copied()
        .map(materialize_recipe)
        .collect()
}

pub fn all_builtin_pivot_styles() -> Vec<BuiltinTableStyleDef> {
    BUILTIN_STYLE_RECIPES
        .iter()
        .filter(|r| r.is_pivot)
        .copied()
        .map(materialize_recipe)
        .collect()
}

pub fn lookup_builtin_table_or_pivot_style(name: &str) -> Option<BuiltinTableStyleDef> {
    let trimmed = name.trim();
    BUILTIN_STYLE_RECIPES
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(trimmed))
        .copied()
        .map(materialize_recipe)
}

pub fn resolve_table_cell_style(
    base_style: &Style,
    table: &TableSpec,
    style_name: &str,
    flags: TableStyleFlags,
    addr: CellAddr,
    theme: &ThemePalette,
) -> Style {
    if !table.rect.contains(addr) {
        return base_style.clone();
    }
    let def = match lookup_builtin_table_or_pivot_style(style_name) {
        Some(d) => d,
        None => return base_style.clone(),
    };

    let is_header = table.header_rows > 0 && addr.row < table.rect.min_row + table.header_rows;
    let is_total = table.totals_rows > 0 && addr.row > table.rect.max_row - table.totals_rows;
    let is_data = !is_header && !is_total;
    let is_first_col = addr.col == table.rect.min_col;
    let is_last_col = addr.col == table.rect.max_col;

    let mut ordered_elements: Vec<&DxfSpec> = Vec::with_capacity(8);

    if let Some(el) = def.element(TableStyleElementKind::WholeTable) {
        ordered_elements.push(&el.dxf);
    }

    if flags.show_column_stripes && is_data {
        let col_offset = (addr.col - table.rect.min_col) as u32;
        let s1 = def
            .element(TableStyleElementKind::FirstColumnStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        let s2 = def
            .element(TableStyleElementKind::SecondColumnStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        let period = s1 + s2;
        if col_offset % period < s1 {
            if let Some(el) = def.element(TableStyleElementKind::FirstColumnStripe) {
                ordered_elements.push(&el.dxf);
            }
        } else if let Some(el) = def.element(TableStyleElementKind::SecondColumnStripe) {
            ordered_elements.push(&el.dxf);
        }
    }

    if flags.show_row_stripes && is_data {
        let data_start_row = table.rect.min_row + table.header_rows;
        let row_offset = addr.row - data_start_row;
        let s1 = def
            .element(TableStyleElementKind::FirstRowStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        let s2 = def
            .element(TableStyleElementKind::SecondRowStripe)
            .map(|e| e.stripe_size.max(1) as u32)
            .unwrap_or(1);
        let period = s1 + s2;
        if row_offset % period < s1 {
            if let Some(el) = def.element(TableStyleElementKind::FirstRowStripe) {
                ordered_elements.push(&el.dxf);
            }
        } else if let Some(el) = def.element(TableStyleElementKind::SecondRowStripe) {
            ordered_elements.push(&el.dxf);
        }
    }

    if flags.show_last_column && is_last_col && !is_header {
        if let Some(el) = def.element(TableStyleElementKind::LastColumn) {
            ordered_elements.push(&el.dxf);
        }
    }
    if flags.show_first_column && is_first_col && !is_header {
        if let Some(el) = def.element(TableStyleElementKind::FirstColumn) {
            ordered_elements.push(&el.dxf);
        }
    }

    if is_total {
        if let Some(el) = def.element(TableStyleElementKind::TotalRow) {
            ordered_elements.push(&el.dxf);
        }
        if flags.show_first_column && is_first_col {
            if let Some(el) = def.element(TableStyleElementKind::FirstTotalCell) {
                ordered_elements.push(&el.dxf);
            }
        }
        if flags.show_last_column && is_last_col {
            if let Some(el) = def.element(TableStyleElementKind::LastTotalCell) {
                ordered_elements.push(&el.dxf);
            }
        }
    }

    if is_header {
        if let Some(el) = def.element(TableStyleElementKind::HeaderRow) {
            ordered_elements.push(&el.dxf);
        }
        if flags.show_first_column && is_first_col {
            if let Some(el) = def.element(TableStyleElementKind::FirstHeaderCell) {
                ordered_elements.push(&el.dxf);
            }
        }
        if flags.show_last_column && is_last_col {
            if let Some(el) = def.element(TableStyleElementKind::LastHeaderCell) {
                ordered_elements.push(&el.dxf);
            }
        }
    }

    let mut out = base_style.clone();
    let mut mask = DxfCascadeMask::default();
    for dxf in ordered_elements.into_iter().rev() {
        apply_single_dxf(&mut out, dxf, &mut mask, theme);
    }
    out
}
