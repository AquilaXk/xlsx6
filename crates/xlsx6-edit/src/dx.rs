use crate::WorkbookEngine;
use std::fmt;
use xlsx6_formula::QueryStats;
use xlsx6_grid::{
    letters_to_col, CellAddr, CellRect, CellValue, GridError, PageMargins, PageSetup, SheetId,
    Style,
};
use xlsx6_ooxml::{CryptoError, OoxmlError};

/// Unified error type returned by `WorkbookEngine` editing, parsing, and serialization operations.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum EngineError {
    Grid(GridError),
    Ooxml(OoxmlError),
    Crypto(CryptoError),
    SheetNotFound(String),
    DuplicateSheetName(String),
    InvalidSheetName(String),
    CannotDeleteLastVisibleSheet,
    InvalidDefinedName(String),
    NamedStyleNotFound(String),
    DuplicateTableName(String),
    OverlappingTable(CellRect),
    TableNotFound(String),
    OverlappingMerge(CellRect),
    InvalidFreezeTarget(String),
    SheetProtected(String),
    WorkbookProtected(String),
    GoalSeekDidNotConverge { iterations: u32, residual: f64 },
    InvalidActionPayload(String),
    PivotConfigError(String),
    InvalidPattern(String),
    ParseError(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Grid(e) => write!(f, "grid coordinate error: {}", e),
            EngineError::Ooxml(e) => write!(f, "OOXML package error: {}", e),
            EngineError::Crypto(e) => write!(f, "OOXML crypto error: {}", e),
            EngineError::SheetNotFound(name) => {
                write!(f, "worksheet '{}' not found in workbook", name)
            }
            EngineError::DuplicateSheetName(name) => {
                write!(f, "worksheet '{}' already exists in workbook", name)
            }
            EngineError::OverlappingMerge(rect) => {
                write!(
                    f,
                    "merge range '{}' overlaps an existing merged region",
                    rect.to_a1_range()
                )
            }
            EngineError::InvalidFreezeTarget(s) => {
                write!(f, "invalid freeze pane top-left cell '{}'", s)
            }
            EngineError::InvalidSheetName(s) => write!(f, "invalid worksheet name: {}", s),
            EngineError::CannotDeleteLastVisibleSheet => {
                write!(f, "cannot delete or hide the last visible worksheet")
            }
            EngineError::InvalidDefinedName(s) => write!(f, "invalid defined name: {}", s),
            EngineError::NamedStyleNotFound(s) => write!(f, "named cell style '{}' not found", s),
            EngineError::DuplicateTableName(s) => write!(f, "table '{}' already exists", s),
            EngineError::OverlappingTable(r) => {
                write!(
                    f,
                    "table range '{}' overlaps existing table",
                    r.to_a1_range()
                )
            }
            EngineError::TableNotFound(s) => write!(f, "table '{}' not found", s),
            EngineError::SheetProtected(s) => write!(f, "worksheet '{}' is protected", s),
            EngineError::WorkbookProtected(s) => {
                write!(f, "workbook structure is protected: {}", s)
            }
            EngineError::GoalSeekDidNotConverge {
                iterations,
                residual,
            } => {
                write!(
                    f,
                    "goal seek did not converge after {} iterations (residual={})",
                    iterations, residual
                )
            }
            EngineError::InvalidActionPayload(s) => {
                write!(f, "invalid editor action payload: {}", s)
            }
            EngineError::PivotConfigError(s) => {
                write!(f, "invalid pivot table configuration: {}", s)
            }
            EngineError::InvalidPattern(s) => {
                write!(f, "invalid search pattern: {}", s)
            }
            EngineError::ParseError(s) => {
                write!(f, "parse error: {}", s)
            }
        }
    }
}

impl std::error::Error for EngineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            EngineError::Grid(e) => Some(e),
            EngineError::Ooxml(e) => Some(e),
            EngineError::Crypto(e) => Some(e),
            _ => None,
        }
    }
}

impl From<GridError> for EngineError {
    fn from(e: GridError) -> Self {
        EngineError::Grid(e)
    }
}

impl From<OoxmlError> for EngineError {
    fn from(e: OoxmlError) -> Self {
        EngineError::Ooxml(e)
    }
}

impl From<CryptoError> for EngineError {
    fn from(e: CryptoError) -> Self {
        EngineError::Crypto(e)
    }
}

/// Ergonomic sheet selector accepting either `SheetId`, `&str`, or `String`.
pub trait IntoSheetSelector {
    fn resolve_sheet(self, eng: &WorkbookEngine) -> Result<SheetId, EngineError>;
}

impl IntoSheetSelector for usize {
    fn resolve_sheet(self, eng: &WorkbookEngine) -> Result<SheetId, EngineError> {
        if self < eng.sheet_count() {
            Ok(SheetId(self as u16))
        } else {
            Err(EngineError::SheetNotFound(format!("index {}", self)))
        }
    }
}

impl IntoSheetSelector for SheetId {
    #[inline]
    fn resolve_sheet(self, eng: &WorkbookEngine) -> Result<SheetId, EngineError> {
        if (self.0 as usize) < eng.sheet_count() {
            Ok(self)
        } else {
            Err(EngineError::SheetNotFound(format!("SheetId({})", self.0)))
        }
    }
}

impl IntoSheetSelector for &str {
    #[inline]
    fn resolve_sheet(self, eng: &WorkbookEngine) -> Result<SheetId, EngineError> {
        eng.sheet_id(self)
            .ok_or_else(|| EngineError::SheetNotFound(self.to_owned()))
    }
}

impl IntoSheetSelector for String {
    #[inline]
    fn resolve_sheet(self, eng: &WorkbookEngine) -> Result<SheetId, EngineError> {
        eng.sheet_id(&self).ok_or(EngineError::SheetNotFound(self))
    }
}

/// Ergonomic cell coordinate selector accepting `"B8"`, `CellAddr`, or `(row, col)` tuples.
pub trait IntoCellCoord {
    fn resolve_addr(self) -> Result<CellAddr, EngineError>;
}

impl IntoCellCoord for CellAddr {
    #[inline]
    fn resolve_addr(self) -> Result<CellAddr, EngineError> {
        Ok(self)
    }
}

impl IntoCellCoord for &str {
    #[inline]
    fn resolve_addr(self) -> Result<CellAddr, EngineError> {
        Ok(CellAddr::from_a1(self)?)
    }
}

impl IntoCellCoord for (u32, u16) {
    #[inline]
    fn resolve_addr(self) -> Result<CellAddr, EngineError> {
        Ok(CellAddr::new(self.0, self.1)?)
    }
}

/// Explicit formula wrapper for typed DX calls (`Formula("=SUM(B2:B10)")`).
#[derive(Debug, Clone, Copy)]
pub struct Formula<'a>(pub &'a str);

/// Typed input payload written to a cell (clear, scalar value, or formula string).
#[derive(Debug, Clone)]
pub enum CellInput {
    Clear,
    Value(CellValue),
    Formula(String),
}

/// Ergonomic cell value conversion accepting Rust numbers, booleans, strings, or `=formula` literals.
pub trait IntoCellInput {
    fn into_cell_input(self) -> CellInput;
}

impl IntoCellInput for CellInput {
    fn into_cell_input(self) -> CellInput {
        self
    }
}

impl IntoCellInput for () {
    fn into_cell_input(self) -> CellInput {
        CellInput::Clear
    }
}

impl IntoCellInput for f64 {
    fn into_cell_input(self) -> CellInput {
        CellInput::Value(CellValue::Number(self))
    }
}

impl IntoCellInput for i64 {
    fn into_cell_input(self) -> CellInput {
        CellInput::Value(CellValue::Number(self as f64))
    }
}

impl IntoCellInput for i32 {
    fn into_cell_input(self) -> CellInput {
        CellInput::Value(CellValue::Number(self as f64))
    }
}

impl IntoCellInput for u32 {
    fn into_cell_input(self) -> CellInput {
        CellInput::Value(CellValue::Number(self as f64))
    }
}

impl IntoCellInput for bool {
    fn into_cell_input(self) -> CellInput {
        CellInput::Value(CellValue::Bool(self))
    }
}

impl<'a> IntoCellInput for Formula<'a> {
    fn into_cell_input(self) -> CellInput {
        let s = self.0.trim();
        if s.starts_with('=') {
            CellInput::Formula(s.to_owned())
        } else {
            CellInput::Formula(format!("={}", s))
        }
    }
}

impl IntoCellInput for &str {
    fn into_cell_input(self) -> CellInput {
        let trimmed = self.trim();
        if trimmed.is_empty() {
            CellInput::Clear
        } else if trimmed.starts_with('=') {
            CellInput::Formula(trimmed.to_owned())
        } else {
            CellInput::Value(CellValue::Text(self.to_owned()))
        }
    }
}

impl IntoCellInput for String {
    fn into_cell_input(self) -> CellInput {
        self.as_str().into_cell_input()
    }
}

/// Scoped fluent worksheet handle providing chainable, low-ceremony layout and authoring methods.
pub struct SheetHandle<'a> {
    pub(crate) eng: &'a mut WorkbookEngine,
    pub(crate) sheet: SheetId,
}

impl<'a> SheetHandle<'a> {
    /// Returns the `SheetId` bound to this handle.
    #[inline]
    pub fn id(&self) -> SheetId {
        self.sheet
    }

    /// Toggles worksheet gridline visibility.
    pub fn show_grid_lines(&mut self, visible: bool) -> &mut Self {
        self.eng.set_show_grid_lines(self.sheet, visible);
        self
    }

    /// Sets the default row height in points for this sheet.
    pub fn default_row_height(&mut self, height_pt: f64) -> &mut Self {
        self.eng.set_default_row_height(self.sheet, height_pt);
        self
    }

    /// Sets the custom height in points for a 1-based row index.
    pub fn row_height(&mut self, row: u32, height_pt: f64) -> &mut Self {
        self.eng.set_row_height(self.sheet, row, height_pt);
        self
    }

    /// Sets the character width of a column addressed by spreadsheet column letters (e.g. `"B"`).
    pub fn col_width(&mut self, col_letters: &str, width: f64) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(col_letters)?;
        self.eng.set_col_width(self.sheet, c, c, width);
        Ok(self)
    }

    /// Sets widths for multiple single columns or column ranges (e.g. `("A:C", 14.0)`).
    pub fn col_widths(&mut self, specs: &[(&str, f64)]) -> Result<&mut Self, EngineError> {
        for &(col_str, w) in specs {
            if let Some(colon) = col_str.find(':') {
                let c1 = letters_to_col(&col_str[..colon])?;
                let c2 = letters_to_col(&col_str[colon + 1..])?;
                self.eng.set_col_width(self.sheet, c1, c2, w);
            } else {
                let c = letters_to_col(col_str)?;
                self.eng.set_col_width(self.sheet, c, c, w);
            }
        }
        Ok(self)
    }

    /// Configures the worksheet's print page margins.
    pub fn page_margins(&mut self, margins: PageMargins) -> &mut Self {
        self.eng.set_page_margins(self.sheet, margins);
        self
    }

    /// Configures the worksheet's print page setup options.
    pub fn page_setup(&mut self, setup: PageSetup) -> &mut Self {
        self.eng.set_page_setup(self.sheet, setup);
        self
    }

    /// Sets frozen panes anchored above and to the left of `top_left_a1`.
    pub fn freeze_panes(&mut self, top_left_a1: &str) -> Result<&mut Self, EngineError> {
        self.eng.set_freeze_panes(self.sheet, top_left_a1)?;
        Ok(self)
    }

    /// Writes a value or formula into `coord` using default cell styling.
    pub fn put<C: IntoCellCoord, V: IntoCellInput>(
        &mut self,
        coord: C,
        val: V,
    ) -> Result<&mut Self, EngineError> {
        let addr = coord.resolve_addr()?;
        self.eng
            .put_cell(self.sheet, addr, val.into_cell_input(), None);
        Ok(self)
    }

    /// Writes a value or formula into `coord` and applies `style`.
    pub fn put_styled<C: IntoCellCoord, V: IntoCellInput>(
        &mut self,
        coord: C,
        val: V,
        style: &Style,
    ) -> Result<&mut Self, EngineError> {
        let addr = coord.resolve_addr()?;
        self.eng
            .put_cell(self.sheet, addr, val.into_cell_input(), Some(style));
        Ok(self)
    }

    /// Applies `style` to every cell within an A1 range string.
    pub fn style_range(&mut self, a1_range: &str, style: &Style) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.apply_style_rect(self.sheet, rect, style);
        Ok(self)
    }

    /// Merges `a1_range`, sets `top_left_val` on its anchor cell, and propagates `style` across all
    /// member cells so borders and fills render without broken perimeter seams in ECMA-376 SpreadsheetML and the reference suite.
    pub fn merge_and_style<V: IntoCellInput>(
        &mut self,
        a1_range: &str,
        top_left_val: V,
        style: &Style,
    ) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng
            .merge_and_style_rect(self.sheet, rect, top_left_val.into_cell_input(), style)?;
        Ok(self)
    }

    /// Returns query execution statistics from the most recent recalculation pass.
    pub fn query_stats(&self) -> QueryStats {
        self.eng.last_query_stats()
    }

    /// Inserts `count` blank rows starting at 1-based row `at_row`.
    pub fn insert_rows(&mut self, at_row: u32, count: u32) -> Result<&mut Self, EngineError> {
        self.eng.insert_rows(self.sheet, at_row, count)?;
        Ok(self)
    }

    /// Deletes `count` rows starting at 1-based row `at_row`.
    pub fn delete_rows(&mut self, at_row: u32, count: u32) -> Result<&mut Self, EngineError> {
        self.eng.delete_rows(self.sheet, at_row, count)?;
        Ok(self)
    }

    /// Moves `count` rows starting at `src_row` to `dst_row`.
    pub fn move_rows(
        &mut self,
        src_row: u32,
        count: u32,
        dst_row: u32,
    ) -> Result<&mut Self, EngineError> {
        self.eng.move_rows(self.sheet, src_row, count, dst_row)?;
        Ok(self)
    }

    /// Inserts `count` blank columns starting at `at_col_letters`.
    pub fn insert_cols(
        &mut self,
        at_col_letters: &str,
        count: u16,
    ) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(at_col_letters)?;
        self.eng.insert_cols(self.sheet, c, count)?;
        Ok(self)
    }

    /// Deletes `count` columns starting at `at_col_letters`.
    pub fn delete_cols(
        &mut self,
        at_col_letters: &str,
        count: u16,
    ) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(at_col_letters)?;
        self.eng.delete_cols(self.sheet, c, count)?;
        Ok(self)
    }

    /// Moves `count` columns starting at `src_col_letters` to `dst_col_letters`.
    pub fn move_cols(
        &mut self,
        src_col_letters: &str,
        count: u16,
        dst_col_letters: &str,
    ) -> Result<&mut Self, EngineError> {
        let sc = letters_to_col(src_col_letters)?;
        let dc = letters_to_col(dst_col_letters)?;
        self.eng.move_cols(self.sheet, sc, count, dc)?;
        Ok(self)
    }

    /// Sets the hidden state for every row in `min_row..=max_row`.
    pub fn hide_rows(
        &mut self,
        min_row: u32,
        max_row: u32,
        hidden: bool,
    ) -> Result<&mut Self, EngineError> {
        for r in min_row..=max_row {
            self.eng.set_row_hidden(self.sheet, r, hidden)?;
        }
        Ok(self)
    }

    /// Sets the hidden state for every column between `min_col_letters` and `max_col_letters`.
    pub fn hide_cols(
        &mut self,
        min_col_letters: &str,
        max_col_letters: &str,
        hidden: bool,
    ) -> Result<&mut Self, EngineError> {
        let c1 = letters_to_col(min_col_letters)?;
        let c2 = letters_to_col(max_col_letters)?;
        self.eng.set_cols_hidden(self.sheet, c1, c2, hidden)?;
        Ok(self)
    }

    /// Auto-fits column widths between `min_col_letters` and `max_col_letters`.
    pub fn autofit_cols(
        &mut self,
        min_col_letters: &str,
        max_col_letters: &str,
    ) -> Result<&mut Self, EngineError> {
        let c1 = letters_to_col(min_col_letters)?;
        let c2 = letters_to_col(max_col_letters)?;
        self.eng.autofit_columns(self.sheet, c1, c2)?;
        Ok(self)
    }

    /// Auto-fits row heights for `min_row..=max_row`.
    pub fn autofit_rows(&mut self, min_row: u32, max_row: u32) -> Result<&mut Self, EngineError> {
        self.eng.autofit_rows(self.sheet, min_row, max_row)?;
        Ok(self)
    }

    /// Sets the worksheet tab accent color from a hex RGB string.
    pub fn tab_color_hex(&mut self, rgb_hex: &str) -> Result<&mut Self, EngineError> {
        let st = Style::new().fill(rgb_hex);
        let color = match st.fill {
            xlsx6_grid::FillSpec::Solid(c) => Some(c),
            _ => None,
        };
        self.eng.set_sheet_tab_color(self.sheet, color)?;
        Ok(self)
    }

    /// Sets the worksheet view zoom percentage.
    pub fn zoom(&mut self, zoom_pct: u16) -> Result<&mut Self, EngineError> {
        self.eng.set_sheet_zoom(self.sheet, zoom_pct)?;
        Ok(self)
    }

    /// Freezes the top `frozen_rows` rows and leftmost `frozen_cols` columns.
    pub fn freeze_rows_cols(
        &mut self,
        frozen_rows: u32,
        frozen_cols: u16,
    ) -> Result<&mut Self, EngineError> {
        self.eng
            .freeze_rows_and_cols(self.sheet, frozen_rows, frozen_cols)?;
        Ok(self)
    }

    /// Updates the sheet's active cell and primary selection rectangle.
    pub fn select_range(
        &mut self,
        active_a1: &str,
        selection_a1_range: &str,
    ) -> Result<&mut Self, EngineError> {
        let active = CellAddr::from_a1(active_a1)?;
        let rect = if selection_a1_range.contains(':') {
            CellRect::from_a1_range(selection_a1_range)?
        } else {
            CellRect::single(CellAddr::from_a1(selection_a1_range)?)
        };
        self.eng
            .set_active_selection(self.sheet, active, xlsx6_grid::Sqref(vec![rect]))?;
        Ok(self)
    }

    /// Applies a partial `StylePatch` over the cells in `a1_range`.
    pub fn patch_style(
        &mut self,
        a1_range: &str,
        patch: &crate::StylePatch,
    ) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .apply_style_patch_to_range(self.sheet, rect, patch)?;
        Ok(self)
    }

    /// Applies a registered named style to `a1_range`.
    pub fn named_style(
        &mut self,
        a1_range: &str,
        style_name: &str,
    ) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .apply_named_cell_style_to_range(self.sheet, rect, style_name)?;
        Ok(self)
    }

    /// Toggles bold font weight across `a1_range`.
    pub fn toggle_bold(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let _ = self.eng.toggle_range_bold(self.sheet, rect)?;
        Ok(self)
    }

    /// Toggles italic font style across `a1_range`.
    pub fn toggle_italic(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let _ = self.eng.toggle_range_italic(self.sheet, rect)?;
        Ok(self)
    }

    /// Adjusts the displayed decimal places of numeric formats across `a1_range` by `delta`.
    pub fn adjust_decimals(&mut self, a1_range: &str, delta: i8) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .adjust_range_decimal_places(self.sheet, rect, delta)?;
        Ok(self)
    }

    /// Adjusts horizontal indentation across `a1_range` by `delta`.
    pub fn adjust_indent(&mut self, a1_range: &str, delta: i8) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.adjust_range_indent(self.sheet, rect, delta)?;
        Ok(self)
    }

    /// Applies a border preset with the given line style and hex RGB color to `a1_range`.
    pub fn border_preset(
        &mut self,
        a1_range: &str,
        preset: crate::BorderPreset,
        line_kind: xlsx6_grid::BorderKind,
        rgb_hex: &str,
    ) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let st = Style::new().color(rgb_hex);
        self.eng
            .set_range_border_preset(self.sheet, rect, preset, line_kind, st.font.color)?;
        Ok(self)
    }

    /// Merges each row in `a1_range` horizontally across its columns.
    pub fn merge_across(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.merge_across(self.sheet, rect)?;
        Ok(self)
    }

    /// Removes all merged cell regions intersecting `a1_range`.
    pub fn unmerge(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let _ = self.eng.unmerge_range(self.sheet, rect)?;
        Ok(self)
    }

    /// Copies top-row values, formulas, and styles downward across `a1_range`.
    pub fn fill_down(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.fill_down(self.sheet, rect)?;
        Ok(self)
    }

    /// Copies leftmost-column values, formulas, and styles rightward across `a1_range`.
    pub fn fill_right(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.fill_right(self.sheet, rect)?;
        Ok(self)
    }

    /// Extends a seed range by `steps` cells in `direction` using `mode`.
    pub fn autofill(
        &mut self,
        seed_a1_range: &str,
        direction: xlsx6_formula::FillAxisDirection,
        steps: u32,
        mode: crate::FillSeriesMode,
    ) -> Result<&mut Self, EngineError> {
        let seed = Self::parse_a1_or_single_rect(seed_a1_range)?;
        let _ = self
            .eng
            .autofill_range(self.sheet, seed, direction, steps, mode)?;
        Ok(self)
    }

    /// Creates a structured spreadsheet table spanning `a1_range`.
    pub fn create_table(
        &mut self,
        name: &str,
        a1_range: &str,
        has_headers: bool,
    ) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        let _ = self
            .eng
            .create_table_from_range(self.sheet, name, rect, has_headers)?;
        Ok(self)
    }

    /// Configures an empty auto-filter covering `a1_range`.
    pub fn auto_filter_range(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.set_auto_filter(
            self.sheet,
            xlsx6_grid::AutoFilterSpec {
                range: rect,
                filter_mode: false,
                columns: Vec::new(),
                sort_state: None,
                uid: None,
            },
        )?;
        Ok(self)
    }

    /// Clears the active auto-filter on this sheet.
    pub fn clear_auto_filter(&mut self) -> Result<&mut Self, EngineError> {
        self.eng.clear_auto_filter(self.sheet)?;
        Ok(self)
    }

    /// Attaches an external URL hyperlink to `a1_coord`.
    pub fn external_hyperlink(
        &mut self,
        a1_coord: &str,
        url: &str,
        display: Option<&str>,
    ) -> Result<&mut Self, EngineError> {
        let addr = CellAddr::from_a1(a1_coord)?;
        let spec = xlsx6_grid::HyperlinkSpec {
            range: CellRect::single(addr),
            target: xlsx6_grid::HyperlinkTarget::ExternalUrl(url.to_owned()),
            location_fragment: None,
            display: display.map(|s| s.to_owned()),
            tooltip: None,
            uid: None,
        };
        self.eng.set_hyperlink(self.sheet, spec, true)?;
        Ok(self)
    }

    /// Attaches an internal workbook location hyperlink to `a1_coord`.
    pub fn internal_hyperlink(
        &mut self,
        a1_coord: &str,
        location_ref: &str,
        display: Option<&str>,
    ) -> Result<&mut Self, EngineError> {
        let addr = CellAddr::from_a1(a1_coord)?;
        let spec = xlsx6_grid::HyperlinkSpec {
            range: CellRect::single(addr),
            target: xlsx6_grid::HyperlinkTarget::InternalLocation(location_ref.to_owned()),
            location_fragment: Some(location_ref.to_owned()),
            display: display.map(|s| s.to_owned()),
            tooltip: None,
            uid: None,
        };
        self.eng.set_hyperlink(self.sheet, spec, true)?;
        Ok(self)
    }

    /// Adds a dropdown list data-validation rule over `a1_range`.
    pub fn dropdown_validation(
        &mut self,
        a1_range: &str,
        csv_or_range: &str,
    ) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let rule = crate::DataValidationRule::list(xlsx6_grid::Sqref(vec![rect]), csv_or_range);
        self.eng.add_data_validation(self.sheet, rule)?;
        Ok(self)
    }

    /// Attaches a plain text note authored by `author` to `coord`.
    pub fn note<C: IntoCellCoord>(
        &mut self,
        coord: C,
        author: &str,
        body: &str,
    ) -> Result<&mut Self, EngineError> {
        let addr = coord.resolve_addr()?;
        self.eng
            .set_cell_note(self.sheet, addr, crate::CellNote::plain(author, body))?;
        Ok(self)
    }

    /// Increments the outline grouping level for rows `min_row..=max_row`.
    pub fn group_rows(&mut self, min_row: u32, max_row: u32) -> Result<&mut Self, EngineError> {
        self.eng.group_rows(self.sheet, min_row, max_row)?;
        Ok(self)
    }

    /// Decrements the outline grouping level for rows `min_row..=max_row`.
    pub fn ungroup_rows(&mut self, min_row: u32, max_row: u32) -> Result<&mut Self, EngineError> {
        self.eng.ungroup_rows(self.sheet, min_row, max_row)?;
        Ok(self)
    }

    /// Increments the outline grouping level for columns between `min_col_letters` and `max_col_letters`.
    pub fn group_cols(
        &mut self,
        min_col_letters: &str,
        max_col_letters: &str,
    ) -> Result<&mut Self, EngineError> {
        let c1 = letters_to_col(min_col_letters)?;
        let c2 = letters_to_col(max_col_letters)?;
        self.eng.group_cols(self.sheet, c1, c2)?;
        Ok(self)
    }

    /// Sets or clears the worksheet print area.
    pub fn print_area(&mut self, a1_range: Option<&str>) -> Result<&mut Self, EngineError> {
        let rect_opt = match a1_range {
            Some(s) => Some(CellRect::from_a1_range(s)?),
            None => None,
        };
        self.eng.set_print_area(self.sheet, rect_opt)?;
        Ok(self)
    }

    /// Inserts a manual horizontal page break after `row`.
    pub fn page_break_after_row(&mut self, row: u32) -> Result<&mut Self, EngineError> {
        self.eng
            .insert_manual_page_break(self.sheet, Some(row), None)?;
        Ok(self)
    }

    /// Inserts a manual vertical page break after `col_letters`.
    pub fn page_break_after_col(&mut self, col_letters: &str) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(col_letters)?;
        self.eng
            .insert_manual_page_break(self.sheet, None, Some(c))?;
        Ok(self)
    }

    /// Protects this sheet with default protection rules and an optional password.
    pub fn protect(&mut self, password: Option<&str>) -> Result<&mut Self, EngineError> {
        self.eng
            .protect_sheet(self.sheet, crate::SheetProtectionSpec::default(), password)?;
        Ok(self)
    }

    /// Unprotects this sheet after verifying the optional password.
    pub fn unprotect(&mut self, password: Option<&str>) -> Result<&mut Self, EngineError> {
        self.eng.unprotect_sheet(self.sheet, password)?;
        Ok(self)
    }

    /// Marks all cells in `a1_range` as unlocked for editing while the sheet is protected.
    pub fn unlock_range(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.set_range_protection_flags(
            self.sheet,
            rect,
            crate::CellProtectionFlags {
                locked: false,
                formula_hidden: false,
            },
        )?;
        Ok(self)
    }

    /// Removes duplicate rows in `a1_range` keyed on the 0-based relative columns `key_cols`.
    pub fn remove_duplicates(
        &mut self,
        a1_range: &str,
        has_header: bool,
        key_cols: &[u16],
    ) -> Result<crate::DeduplicateReport, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng
            .remove_duplicates_in_range(self.sheet, rect, has_header, key_cols)
    }

    /// Trims leading/trailing whitespace and strips control characters in text cells within `a1_range`.
    pub fn trim_and_clean(&mut self, a1_range: &str) -> Result<usize, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.trim_and_clean_range(self.sheet, rect)
    }

    /// Applies a text case transformation (`mode`) across text cells in `a1_range`.
    pub fn transform_case(
        &mut self,
        a1_range: &str,
        mode: crate::TextCaseTransform,
    ) -> Result<usize, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.change_text_case_range(self.sheet, rect, mode)
    }

    /// Runs pattern-based Flash Fill from `source_col_letters` into `target_col_letters` over `min_row..=max_row`.
    pub fn flash_fill(
        &mut self,
        source_col_letters: &str,
        target_col_letters: &str,
        min_row: u32,
        max_row: u32,
    ) -> Result<usize, EngineError> {
        let sc = letters_to_col(source_col_letters)?;
        let tc = letters_to_col(target_col_letters)?;
        self.eng
            .flash_fill_column(self.sheet, sc, tc, min_row, max_row)
    }

    /// Computes quick summary statistics (sum, average, count, min, max) over `a1_range`.
    pub fn quick_stats(
        &self,
        a1_range: &str,
        visible_only: bool,
    ) -> Result<crate::SelectionQuickStats, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .compute_selection_quick_stats(self.sheet, rect, visible_only)
    }

    /// Exports `a1_range` to a delimited CSV string.
    pub fn export_csv(&self, a1_range: &str, delimiter: char) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .export_range_delimited(self.sheet, rect, delimiter, false)
    }

    /// Exports `a1_range` as a GitHub-flavored Markdown table string.
    pub fn export_markdown(&self, a1_range: &str) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.export_range_to_markdown_table(self.sheet, rect)
    }

    /// Exports `a1_range` as a JSON array of row record objects.
    pub fn export_json(&self, a1_range: &str) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.export_range_to_json_records(self.sheet, rect)
    }

    /// Exports `a1_range` as a styled HTML `<table>` snippet.
    pub fn export_styled_html(&mut self, a1_range: &str) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.export_range_to_styled_html(self.sheet, rect)
    }

    /// Profiles each column of `a1_range` to summarize types, nulls, distinct values, and numeric bounds.
    pub fn profile_columns(
        &self,
        a1_range: &str,
        has_headers: bool,
    ) -> Result<Vec<crate::ColumnDataProfile>, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng
            .profile_range_columns(self.sheet, rect, has_headers)
    }

    fn parse_a1_or_single_rect(a1_or_range: &str) -> Result<CellRect, EngineError> {
        let trimmed = a1_or_range.trim();
        if trimmed.contains(':') {
            Ok(CellRect::from_a1_range(trimmed)?)
        } else {
            Ok(CellRect::single(CellAddr::from_a1(trimmed)?))
        }
    }
}
