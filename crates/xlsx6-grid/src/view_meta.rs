use crate::cf::Sqref;
use crate::coord::{CellAddr, CellRect};
use crate::style::FontSpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SheetVisibility {
    #[default]
    Visible,
    Hidden,
    VeryHidden,
}

impl SheetVisibility {
    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "hidden" => SheetVisibility::Hidden,
            "veryHidden" => SheetVisibility::VeryHidden,
            _ => SheetVisibility::Visible,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            SheetVisibility::Visible => "visible",
            SheetVisibility::Hidden => "hidden",
            SheetVisibility::VeryHidden => "veryHidden",
        }
    }
}

/// OOXML sheet part kind (`worksheet`, `chartsheet`, `macrosheet`, or `dialogsheet`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SheetKind {
    #[default]
    Worksheet,
    Chartsheet,
    Macrosheet,
    Dialogsheet,
}

impl SheetKind {
    /// Classifies an OOXML relationship `Type` URI into a [`SheetKind`].
    pub fn from_rel_type(rel_type: &str) -> Self {
        let lower = rel_type.to_ascii_lowercase();
        if lower.ends_with("/chartsheet") {
            Self::Chartsheet
        } else if lower.ends_with("/xlmacrosheet") || lower.ends_with("/macrosheet") {
            Self::Macrosheet
        } else if lower.ends_with("/dialogsheet") {
            Self::Dialogsheet
        } else {
            Self::Worksheet
        }
    }

    /// Classifies an OPC package part path (e.g. `xl/chartsheets/sheet1.xml`) into a [`SheetKind`].
    pub fn from_part_path(part_path: &str) -> Self {
        let lower = part_path.to_ascii_lowercase();
        if lower.contains("/chartsheets/") || lower.starts_with("chartsheets/") {
            Self::Chartsheet
        } else if lower.contains("/macrosheets/") || lower.starts_with("macrosheets/") {
            Self::Macrosheet
        } else if lower.contains("/dialogsheets/") || lower.starts_with("dialogsheets/") {
            Self::Dialogsheet
        } else {
            Self::Worksheet
        }
    }

    /// Returns the ECMA-376 / MS-XLSX relationship `Type` URI for this sheet kind.
    pub fn ooxml_rel_type(self) -> &'static str {
        match self {
            Self::Worksheet => {
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet"
            }
            Self::Chartsheet => {
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet"
            }
            Self::Macrosheet => {
                "http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet"
            }
            Self::Dialogsheet => {
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/dialogsheet"
            }
        }
    }

    /// Returns the OPC `[Content_Types].xml` `ContentType` for this sheet kind.
    pub fn ooxml_content_type(self) -> &'static str {
        match self {
            Self::Worksheet => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"
            }
            Self::Chartsheet => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"
            }
            Self::Macrosheet => "application/vnd.ms-excel.macrosheet+xml",
            Self::Dialogsheet => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.dialogsheet+xml"
            }
        }
    }

    /// Returns the OPC directory segment under `xl/` for this sheet kind.
    pub fn ooxml_part_dir(self) -> &'static str {
        match self {
            Self::Worksheet => "worksheets",
            Self::Chartsheet => "chartsheets",
            Self::Macrosheet => "macrosheets",
            Self::Dialogsheet => "dialogsheets",
        }
    }
}

/// OOXML workbook main part content type distinguishing `.xlsx`, `.xlsm`, `.xltx`, and `.xltm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum WorkbookContentKind {
    /// Standard workbook (`.xlsx`).
    #[default]
    Workbook,
    /// Macro-enabled workbook (`.xlsm`).
    MacroEnabledWorkbook,
    /// Standard template (`.xltx`).
    Template,
    /// Macro-enabled template (`.xltm`).
    MacroEnabledTemplate,
}

impl WorkbookContentKind {
    /// Classifies an OPC `[Content_Types].xml` workbook main `ContentType` string.
    pub fn from_content_type(ct: &str) -> Self {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("template.macroenabled") {
            Self::MacroEnabledTemplate
        } else if lower.contains("sheet.macroenabled") || lower.contains("macroenabled") {
            Self::MacroEnabledWorkbook
        } else if lower.contains("template.main") {
            Self::Template
        } else {
            Self::Workbook
        }
    }

    /// Returns the OPC `[Content_Types].xml` `ContentType` string for `/xl/workbook.xml`.
    pub fn as_content_type(self) -> &'static str {
        match self {
            Self::Workbook => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"
            }
            Self::MacroEnabledWorkbook => "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
            Self::Template => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml"
            }
            Self::MacroEnabledTemplate => "application/vnd.ms-excel.template.macroEnabled.main+xml",
        }
    }

    /// Returns `true` if this workbook content type permits VBA/XLM macros (`.xlsm` or `.xltm`).
    #[inline]
    pub fn is_macro_enabled(self) -> bool {
        matches!(
            self,
            Self::MacroEnabledWorkbook | Self::MacroEnabledTemplate
        )
    }

    /// Returns `true` if this workbook content type is a template (`.xltx` or `.xltm`).
    #[inline]
    pub fn is_template(self) -> bool {
        matches!(self, Self::Template | Self::MacroEnabledTemplate)
    }

    /// Upgrades a standard workbook or template to its macro-enabled counterpart.
    #[inline]
    pub fn with_macros_enabled(self) -> Self {
        match self {
            Self::Workbook | Self::MacroEnabledWorkbook => Self::MacroEnabledWorkbook,
            Self::Template | Self::MacroEnabledTemplate => Self::MacroEnabledTemplate,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PaneQuadrant {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl PaneQuadrant {
    pub fn from_ooxml_str(s: &str) -> Option<Self> {
        match s {
            "topLeft" => Some(PaneQuadrant::TopLeft),
            "topRight" => Some(PaneQuadrant::TopRight),
            "bottomLeft" => Some(PaneQuadrant::BottomLeft),
            "bottomRight" => Some(PaneQuadrant::BottomRight),
            _ => None,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            PaneQuadrant::TopLeft => "topLeft",
            PaneQuadrant::TopRight => "topRight",
            PaneQuadrant::BottomLeft => "bottomLeft",
            PaneQuadrant::BottomRight => "bottomRight",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneState {
    Frozen,
    FrozenSplit,
    Split,
}

impl PaneState {
    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "frozen" => PaneState::Frozen,
            "frozenSplit" => PaneState::FrozenSplit,
            _ => PaneState::Split,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            PaneState::Frozen => "frozen",
            PaneState::FrozenSplit => "frozenSplit",
            PaneState::Split => "split",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetPaneSpec {
    pub x_split: f64,
    pub y_split: f64,
    pub top_left_cell: Option<CellAddr>,
    pub active_pane: PaneQuadrant,
    pub state: PaneState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneSelectionSpec {
    pub pane: Option<PaneQuadrant>,
    pub active_cell: Option<CellAddr>,
    pub sqref: Option<Sqref>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetViewSpec {
    pub workbook_view_id: u32,
    pub show_grid_lines: bool,
    pub show_row_col_headers: bool,
    pub show_zeros: bool,
    pub right_to_left: bool,
    pub tab_selected: bool,
    pub zoom_scale: Option<u16>,
    pub zoom_scale_normal: Option<u16>,
    pub top_left_cell: Option<CellAddr>,
    pub default_grid_color: bool,
    pub color_id: Option<u16>,
    pub pane: Option<SheetPaneSpec>,
    pub selections: Vec<PaneSelectionSpec>,
}

impl Default for SheetViewSpec {
    fn default() -> Self {
        Self {
            workbook_view_id: 0,
            show_grid_lines: true,
            show_row_col_headers: true,
            show_zeros: true,
            right_to_left: false,
            tab_selected: false,
            zoom_scale: None,
            zoom_scale_normal: None,
            top_left_cell: None,
            default_grid_color: true,
            color_id: None,
            pane: None,
            selections: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkbookViewSpec {
    pub x_window: Option<i32>,
    pub y_window: Option<i32>,
    pub window_width: Option<u32>,
    pub window_height: Option<u32>,
    pub active_tab: u16,
    pub first_sheet: u16,
    pub show_horizontal_scroll: bool,
    pub show_vertical_scroll: bool,
    pub show_sheet_tabs: bool,
    pub minimized: bool,
    pub visibility: SheetVisibility,
    pub tab_ratio: Option<u16>,
    pub auto_filter_date_grouping: bool,
}

impl Default for WorkbookViewSpec {
    fn default() -> Self {
        Self {
            x_window: None,
            y_window: None,
            window_width: None,
            window_height: None,
            active_tab: 0,
            first_sheet: 0,
            show_horizontal_scroll: true,
            show_vertical_scroll: true,
            show_sheet_tabs: true,
            minimized: false,
            visibility: SheetVisibility::Visible,
            tab_ratio: None,
            auto_filter_date_grouping: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CalcMode {
    #[default]
    Auto,
    AutoNoTable,
    Manual,
}

impl CalcMode {
    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "manual" => CalcMode::Manual,
            "autoNoTable" => CalcMode::AutoNoTable,
            _ => CalcMode::Auto,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            CalcMode::Auto => "auto",
            CalcMode::AutoNoTable => "autoNoTable",
            CalcMode::Manual => "manual",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalcPrSpec {
    pub calc_id: Option<u32>,
    pub calc_mode: CalcMode,
    pub full_calc_on_load: bool,
    pub iterate: bool,
    pub iterate_count: u32,
    pub iterate_delta: f64,
    pub force_full_calc: bool,
}

impl Default for CalcPrSpec {
    fn default() -> Self {
        Self {
            calc_id: Some(191_029),
            calc_mode: CalcMode::Auto,
            full_calc_on_load: false,
            iterate: false,
            iterate_count: 100,
            iterate_delta: 0.001,
            force_full_calc: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinedNameRecord {
    pub name: String,
    pub local_sheet_id: Option<u16>,
    pub formula: String,
    pub hidden: bool,
    pub comment: Option<String>,
}

impl DefinedNameRecord {
    pub fn new(name: impl Into<String>, formula: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            local_sheet_id: None,
            formula: formula.into(),
            hidden: false,
            comment: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HyperlinkTarget {
    ExternalUrl(String),
    InternalLocation(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperlinkSpec {
    pub range: CellRect,
    pub target: HyperlinkTarget,
    pub location_fragment: Option<String>,
    pub display: Option<String>,
    pub tooltip: Option<String>,
    pub uid: Option<String>,
}

impl HyperlinkSpec {
    pub fn external(range: CellRect, url: impl Into<String>) -> Self {
        Self {
            range,
            target: HyperlinkTarget::ExternalUrl(url.into()),
            location_fragment: None,
            display: None,
            tooltip: None,
            uid: None,
        }
    }

    pub fn internal(range: CellRect, location: impl Into<String>) -> Self {
        Self {
            range,
            target: HyperlinkTarget::InternalLocation(location.into()),
            location_fragment: None,
            display: None,
            tooltip: None,
            uid: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderFooterSpec {
    pub odd_header: Option<String>,
    pub odd_footer: Option<String>,
    pub even_header: Option<String>,
    pub even_footer: Option<String>,
    pub first_header: Option<String>,
    pub first_footer: Option<String>,
    pub different_odd_even: bool,
    pub different_first: bool,
}

impl HeaderFooterSpec {
    pub fn is_empty(&self) -> bool {
        self.odd_header.is_none()
            && self.odd_footer.is_none()
            && self.even_header.is_none()
            && self.even_footer.is_none()
            && self.first_header.is_none()
            && self.first_footer.is_none()
            && !self.different_odd_even
            && !self.different_first
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichTextRun {
    pub text: String,
    pub font: Option<FontSpec>,
}
