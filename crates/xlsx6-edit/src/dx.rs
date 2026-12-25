use crate::WorkbookEngine;
use std::fmt;
use xlsx6_formula::QueryStats;
use xlsx6_grid::{
    letters_to_col, CellAddr, CellRect, CellValue, GridError, PageMargins, PageSetup, SheetId,
    Style,
};
use xlsx6_ooxml::OoxmlError;

#[derive(Debug, Clone, PartialEq)]
pub enum EngineError {
    Grid(GridError),
    Ooxml(OoxmlError),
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
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Grid(e) => write!(f, "grid coordinate error: {}", e),
            EngineError::Ooxml(e) => write!(f, "OOXML package error: {:?}", e),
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
        }
    }
}

impl std::error::Error for EngineError {}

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
    #[inline]
    pub fn id(&self) -> SheetId {
        self.sheet
    }

    pub fn show_grid_lines(&mut self, visible: bool) -> &mut Self {
        self.eng.set_show_grid_lines(self.sheet, visible);
        self
    }

    pub fn default_row_height(&mut self, height_pt: f64) -> &mut Self {
        self.eng.set_default_row_height(self.sheet, height_pt);
        self
    }

    pub fn row_height(&mut self, row: u32, height_pt: f64) -> &mut Self {
        self.eng.set_row_height(self.sheet, row, height_pt);
        self
    }

    pub fn col_width(&mut self, col_letters: &str, width: f64) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(col_letters)?;
        self.eng.set_col_width(self.sheet, c, c, width);
        Ok(self)
    }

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

    pub fn page_margins(&mut self, margins: PageMargins) -> &mut Self {
        self.eng.set_page_margins(self.sheet, margins);
        self
    }

    pub fn page_setup(&mut self, setup: PageSetup) -> &mut Self {
        self.eng.set_page_setup(self.sheet, setup);
        self
    }

    pub fn freeze_panes(&mut self, top_left_a1: &str) -> Result<&mut Self, EngineError> {
        self.eng.set_freeze_panes(self.sheet, top_left_a1)?;
        Ok(self)
    }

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

    pub fn style_range(&mut self, a1_range: &str, style: &Style) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.apply_style_rect(self.sheet, rect, style);
        Ok(self)
    }

    /// Merges `a1_range`, sets `top_left_val` on its anchor cell, and propagates `style` across all
    /// member cells so borders and fills render without broken perimeter seams in Excel and Calc.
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

    pub fn query_stats(&self) -> QueryStats {
        self.eng.last_query_stats()
    }

    pub fn insert_rows(&mut self, at_row: u32, count: u32) -> Result<&mut Self, EngineError> {
        self.eng.insert_rows(self.sheet, at_row, count)?;
        Ok(self)
    }

    pub fn delete_rows(&mut self, at_row: u32, count: u32) -> Result<&mut Self, EngineError> {
        self.eng.delete_rows(self.sheet, at_row, count)?;
        Ok(self)
    }

    pub fn move_rows(
        &mut self,
        src_row: u32,
        count: u32,
        dst_row: u32,
    ) -> Result<&mut Self, EngineError> {
        self.eng.move_rows(self.sheet, src_row, count, dst_row)?;
        Ok(self)
    }

    pub fn insert_cols(
        &mut self,
        at_col_letters: &str,
        count: u16,
    ) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(at_col_letters)?;
        self.eng.insert_cols(self.sheet, c, count)?;
        Ok(self)
    }

    pub fn delete_cols(
        &mut self,
        at_col_letters: &str,
        count: u16,
    ) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(at_col_letters)?;
        self.eng.delete_cols(self.sheet, c, count)?;
        Ok(self)
    }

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

    pub fn autofit_rows(&mut self, min_row: u32, max_row: u32) -> Result<&mut Self, EngineError> {
        self.eng.autofit_rows(self.sheet, min_row, max_row)?;
        Ok(self)
    }

    pub fn tab_color_hex(&mut self, rgb_hex: &str) -> Result<&mut Self, EngineError> {
        let st = Style::new().fill(rgb_hex);
        let color = match st.fill {
            xlsx6_grid::FillSpec::Solid(c) => Some(c),
            _ => None,
        };
        self.eng.set_sheet_tab_color(self.sheet, color)?;
        Ok(self)
    }

    pub fn zoom(&mut self, zoom_pct: u16) -> Result<&mut Self, EngineError> {
        self.eng.set_sheet_zoom(self.sheet, zoom_pct)?;
        Ok(self)
    }

    pub fn freeze_rows_cols(
        &mut self,
        frozen_rows: u32,
        frozen_cols: u16,
    ) -> Result<&mut Self, EngineError> {
        self.eng
            .freeze_rows_and_cols(self.sheet, frozen_rows, frozen_cols)?;
        Ok(self)
    }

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

    pub fn toggle_bold(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let _ = self.eng.toggle_range_bold(self.sheet, rect)?;
        Ok(self)
    }

    pub fn toggle_italic(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let _ = self.eng.toggle_range_italic(self.sheet, rect)?;
        Ok(self)
    }

    pub fn adjust_decimals(&mut self, a1_range: &str, delta: i8) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .adjust_range_decimal_places(self.sheet, rect, delta)?;
        Ok(self)
    }

    pub fn adjust_indent(&mut self, a1_range: &str, delta: i8) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.adjust_range_indent(self.sheet, rect, delta)?;
        Ok(self)
    }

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

    pub fn merge_across(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.merge_across(self.sheet, rect)?;
        Ok(self)
    }

    pub fn unmerge(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        let _ = self.eng.unmerge_range(self.sheet, rect)?;
        Ok(self)
    }

    pub fn fill_down(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.fill_down(self.sheet, rect)?;
        Ok(self)
    }

    pub fn fill_right(&mut self, a1_range: &str) -> Result<&mut Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng.fill_right(self.sheet, rect)?;
        Ok(self)
    }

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

    pub fn clear_auto_filter(&mut self) -> Result<&mut Self, EngineError> {
        self.eng.clear_auto_filter(self.sheet)?;
        Ok(self)
    }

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

    pub fn group_rows(&mut self, min_row: u32, max_row: u32) -> Result<&mut Self, EngineError> {
        self.eng.group_rows(self.sheet, min_row, max_row)?;
        Ok(self)
    }

    pub fn ungroup_rows(&mut self, min_row: u32, max_row: u32) -> Result<&mut Self, EngineError> {
        self.eng.ungroup_rows(self.sheet, min_row, max_row)?;
        Ok(self)
    }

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

    pub fn print_area(&mut self, a1_range: Option<&str>) -> Result<&mut Self, EngineError> {
        let rect_opt = match a1_range {
            Some(s) => Some(CellRect::from_a1_range(s)?),
            None => None,
        };
        self.eng.set_print_area(self.sheet, rect_opt)?;
        Ok(self)
    }

    pub fn page_break_after_row(&mut self, row: u32) -> Result<&mut Self, EngineError> {
        self.eng
            .insert_manual_page_break(self.sheet, Some(row), None)?;
        Ok(self)
    }

    pub fn page_break_after_col(&mut self, col_letters: &str) -> Result<&mut Self, EngineError> {
        let c = letters_to_col(col_letters)?;
        self.eng
            .insert_manual_page_break(self.sheet, None, Some(c))?;
        Ok(self)
    }

    pub fn protect(&mut self, password: Option<&str>) -> Result<&mut Self, EngineError> {
        self.eng
            .protect_sheet(self.sheet, crate::SheetProtectionSpec::default(), password)?;
        Ok(self)
    }

    pub fn unprotect(&mut self, password: Option<&str>) -> Result<&mut Self, EngineError> {
        self.eng.unprotect_sheet(self.sheet, password)?;
        Ok(self)
    }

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

    pub fn trim_and_clean(&mut self, a1_range: &str) -> Result<usize, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.trim_and_clean_range(self.sheet, rect)
    }

    pub fn transform_case(
        &mut self,
        a1_range: &str,
        mode: crate::TextCaseTransform,
    ) -> Result<usize, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.change_text_case_range(self.sheet, rect, mode)
    }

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

    pub fn quick_stats(
        &self,
        a1_range: &str,
        visible_only: bool,
    ) -> Result<crate::SelectionQuickStats, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .compute_selection_quick_stats(self.sheet, rect, visible_only)
    }

    pub fn export_csv(&self, a1_range: &str, delimiter: char) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .export_range_delimited(self.sheet, rect, delimiter, false)
    }

    pub fn export_markdown(&self, a1_range: &str) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.export_range_to_markdown_table(self.sheet, rect)
    }

    pub fn export_json(&self, a1_range: &str) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.export_range_to_json_records(self.sheet, rect)
    }

    pub fn export_styled_html(&mut self, a1_range: &str) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng.export_range_to_styled_html(self.sheet, rect)
    }

    pub fn render_svg(
        &mut self,
        a1_range: &str,
        config: crate::HeadlessRenderConfig,
    ) -> Result<String, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .render_worksheet_range_to_svg(self.sheet, rect, config)
    }

    pub fn render_png(
        &mut self,
        a1_range: &str,
        config: crate::PixelCanvasConfig,
    ) -> Result<Vec<u8>, EngineError> {
        let rect = Self::parse_a1_or_single_rect(a1_range)?;
        self.eng
            .render_viewport_to_png_bytes(self.sheet, rect, config)
    }

    pub fn interpolate_missing(
        &mut self,
        a1_range: &str,
        mode: crate::MissingCellInterpolationMode,
    ) -> Result<usize, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.eng
            .interpolate_missing_cells_in_range(self.sheet, rect, mode)
    }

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
