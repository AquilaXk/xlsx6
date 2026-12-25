//! Ergonomic DX-friendly Rust SDK (`WorkbookBuilder`, `CellRef`, `RangeQuery`, `RenderOptions`)
//! plus `WorkbookEngine` introspection APIs (`explain_calc_plan`, `diagnose_sheet_formulas`,
//! `preserved_ooxml_charts`, `evaluate_sheet_sparklines`).

use xlsx6_formula::{
    diagnose_formula_rich, CalcExecutionPlan, CalcQueryOptimizer, CostModel, FormulaDiagnostic,
};
use xlsx6_grid::{
    CellAddr, CellRect, CellValue, PageMargins, PageSetup, SheetId, SparseSheet, Style,
    StyleRegistry, TableSpec,
};

use crate::chart_renderer::{extract_ooxml_charts_from_parts, ParsedOoxmlChart};
use crate::pdf_export::PdfExportOptions;
use crate::sheet_renderer::RenderPageOptions;
use crate::sparklines_charts::{ChartSpec, EvaluatedSparkline};
use crate::ttf_engine::FontRegistry;
use crate::{
    CellInput, EngineError, IntoCellCoord, IntoCellInput, IntoSheetSelector, WorkbookEngine,
};

/// Strongly-typed cell coordinate wrapper for ergonomic DX calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellRef {
    pub sheet: SheetId,
    pub addr: CellAddr,
}

impl CellRef {
    pub fn new(sheet: SheetId, row: u32, col: u16) -> Result<Self, EngineError> {
        Ok(Self {
            sheet,
            addr: CellAddr::new(row, col)?,
        })
    }

    pub fn from_a1(sheet: SheetId, a1: &str) -> Result<Self, EngineError> {
        Ok(Self {
            sheet,
            addr: CellAddr::from_a1(a1)?,
        })
    }

    pub fn to_a1(self) -> String {
        self.addr.to_a1()
    }
}

/// Fluent builder for constructing styled, formula-driven multi-sheet workbooks in a few lines.
pub struct WorkbookBuilder {
    engine: WorkbookEngine,
    active_sheet: SheetId,
}

impl WorkbookBuilder {
    /// Starts a new workbook with an initial sheet named `first_sheet`.
    pub fn new(first_sheet: impl Into<String>) -> Self {
        Self {
            engine: WorkbookEngine::new(first_sheet),
            active_sheet: SheetId(0),
        }
    }

    /// Starts a new workbook with a specific default font family and point size (e.g. `("Liberation Sans", 10.0)`).
    pub fn with_font(first_sheet: impl Into<String>, family: &str, size_pt: f64) -> Self {
        Self {
            engine: WorkbookEngine::with_default_font(first_sheet, family, size_pt),
            active_sheet: SheetId(0),
        }
    }

    /// Adds or selects a worksheet as the active target for subsequent chained calls.
    pub fn sheet(mut self, name: impl Into<String>) -> Self {
        let s = name.into();
        let sid = match self.engine.sheet_id(&s) {
            Some(id) => id,
            None => self.engine.add_sheet(s),
        };
        self.active_sheet = sid;
        self
    }

    /// Sets a single cell value or formula (`"=SUM(B2:B10)"`) on the active sheet.
    pub fn cell<C: IntoCellCoord, V: IntoCellInput>(
        mut self,
        coord: C,
        value: V,
    ) -> Result<Self, EngineError> {
        self.engine.set(self.active_sheet, coord, value)?;
        Ok(self)
    }

    /// Sets a cell value/formula with an explicit `Style` in one call.
    pub fn styled_cell<C: IntoCellCoord, V: IntoCellInput>(
        mut self,
        coord: C,
        value: V,
        style: &Style,
    ) -> Result<Self, EngineError> {
        self.engine
            .set_styled(self.active_sheet, coord, value, style)?;
        Ok(self)
    }

    /// Writes a header row starting at `start_coord` with optional shared header `Style`.
    pub fn header_row<C: IntoCellCoord>(
        mut self,
        start_coord: C,
        headers: &[&str],
        style: Option<&Style>,
    ) -> Result<Self, EngineError> {
        let start = start_coord.resolve_addr()?;
        for (i, &hdr) in headers.iter().enumerate() {
            let addr = CellAddr::new(start.row, start.col + i as u16)?;
            if let Some(st) = style {
                self.engine.set_styled(self.active_sheet, addr, hdr, st)?;
            } else {
                self.engine.set(self.active_sheet, addr, hdr)?;
            }
        }
        Ok(self)
    }

    /// Writes a 2D table of rows starting at `start_coord`.
    pub fn table_rows<C: IntoCellCoord, V: IntoCellInput + Clone>(
        mut self,
        start_coord: C,
        rows: &[Vec<V>],
    ) -> Result<Self, EngineError> {
        let start = start_coord.resolve_addr()?;
        for (ri, row) in rows.iter().enumerate() {
            for (ci, val) in row.iter().enumerate() {
                let addr = CellAddr::new(start.row + ri as u32, start.col + ci as u16)?;
                self.engine.set(self.active_sheet, addr, val.clone())?;
            }
        }
        Ok(self)
    }

    /// Applies `style` across an A1 range (e.g. `"A1:F1"`) on the active sheet.
    pub fn style_range(mut self, a1_range: &str, style: &Style) -> Result<Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.engine.apply_style_rect(self.active_sheet, rect, style);
        Ok(self)
    }

    /// Merges an A1 range and optionally sets its top-left label & style.
    pub fn merge_banner(
        mut self,
        a1_range: &str,
        text: &str,
        style: &Style,
    ) -> Result<Self, EngineError> {
        let rect = CellRect::from_a1_range(a1_range)?;
        self.engine.merge_and_style_rect(
            self.active_sheet,
            rect,
            CellInput::Value(CellValue::Text(text.to_owned())),
            style,
        )?;
        Ok(self)
    }

    /// Sets column widths via `(column_letter, width_chars)` pairs on the active sheet.
    pub fn col_widths(mut self, widths: &[(&str, f64)]) -> Result<Self, EngineError> {
        for &(col_str, w) in widths {
            let col = xlsx6_grid::letters_to_col(col_str)?;
            self.engine.set_col_width(self.active_sheet, col, col, w);
        }
        Ok(self)
    }

    /// Sets row height in points on the active sheet.
    pub fn row_height(mut self, row: u32, height_pt: f64) -> Self {
        self.engine
            .set_row_height(self.active_sheet, row, height_pt);
        self
    }

    /// Configures page setup & margins on the active sheet.
    pub fn page_layout(mut self, setup: PageSetup, margins: PageMargins) -> Self {
        self.engine.set_page_setup(self.active_sheet, setup);
        self.engine.set_page_margins(self.active_sheet, margins);
        self
    }

    /// Recalculates all formulas and returns the built `WorkbookEngine`.
    pub fn build(mut self) -> WorkbookEngine {
        self.engine.recalculate_all();
        self.engine
    }
}

/// Fluent read-only range query builder over a worksheet rectangular region.
pub struct RangeQuery<'a> {
    engine: &'a WorkbookEngine,
    sheet: SheetId,
    rect: CellRect,
}

impl<'a> RangeQuery<'a> {
    pub fn new(engine: &'a WorkbookEngine, sheet: SheetId, rect: CellRect) -> Self {
        Self {
            engine,
            sheet,
            rect,
        }
    }

    /// Collects all non-blank `(CellAddr, CellValue)` pairs in the range using bitboard TZCNT iteration.
    pub fn non_blank_cells(&self) -> Vec<(CellAddr, CellValue)> {
        let Some(sh) = self.engine.sheet_ref(self.sheet) else {
            return Vec::new();
        };
        sh.iter_populated_in_rect(
            self.rect.min_row,
            self.rect.min_col,
            self.rect.max_row,
            self.rect.max_col,
        )
        .into_iter()
        .filter(|(_, c)| !c.value.is_blank())
        .map(|(a, c)| (a, c.value.clone()))
        .collect()
    }

    /// Returns all finite numeric values inside this range.
    pub fn numbers(&self) -> Vec<f64> {
        self.non_blank_cells()
            .into_iter()
            .filter_map(|(_, v)| match v {
                CellValue::Number(n) if n.is_finite() => Some(n),
                _ => None,
            })
            .collect()
    }

    /// Fast sum of numeric cells in the range.
    pub fn sum(&self) -> f64 {
        self.numbers().into_iter().sum()
    }

    /// Counts cells matching an arbitrary Rust predicate closure.
    pub fn count_where<F: Fn(&CellValue) -> bool>(&self, pred: F) -> usize {
        self.non_blank_cells()
            .into_iter()
            .filter(|(_, v)| pred(v))
            .count()
    }
}

/// Alias for unified rendering options exposed cleanly in the DX API.
pub type RenderOptions = RenderPageOptions;

impl WorkbookEngine {
    /// Immutable read-only reference to an underlying `SparseSheet`.
    #[inline]
    pub fn sheet_ref(&self, sheet: SheetId) -> Option<&SparseSheet> {
        self.sheets.get(sheet.0 as usize)
    }

    /// Read-only access to the flyweight `StyleRegistry`.
    #[inline]
    pub fn styles_registry(&self) -> &StyleRegistry {
        &self.styles
    }

    /// Returns all structured tables anchored on worksheet `sheet`.
    pub fn tables_for_sheet(&self, sheet: SheetId) -> Vec<TableSpec> {
        self.tables
            .iter()
            .filter(|t| t.sheet_id == sheet)
            .cloned()
            .collect()
    }

    /// Returns all charts anchored on worksheet `sheet`.
    pub fn charts_for_sheet(&self, sheet: SheetId) -> Vec<ChartSpec> {
        self.charts()
            .into_iter()
            .filter(|c| c.anchor_sheet == sheet)
            .cloned()
            .collect()
    }

    /// Evaluates every sparkline group attached to `sheet` into flat `EvaluatedSparkline` items.
    pub fn evaluate_sheet_sparklines(
        &self,
        sheet: SheetId,
    ) -> Result<Vec<EvaluatedSparkline>, EngineError> {
        let groups = self.sparkline_groups(sheet)?;
        let mut out = Vec::new();
        for g in groups {
            if let Ok(items) = self.evaluate_sparkline_group(sheet, g) {
                out.extend(items);
            }
        }
        Ok(out)
    }

    /// Extracts any OOXML charts preserved from an imported `.xlsx` package (`xl/charts/chart*.xml`).
    pub fn preserved_ooxml_charts(&self) -> Vec<ParsedOoxmlChart> {
        extract_ooxml_charts_from_parts(&self.preserved_parts)
    }

    /// Creates a fluent `RangeQuery` over an A1 range on `sheet`.
    pub fn range_query<S: IntoSheetSelector>(
        &self,
        sheet: S,
        a1_range: &str,
    ) -> Result<RangeQuery<'_>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let rect = CellRect::from_a1_range(a1_range)?;
        Ok(RangeQuery::new(self, sid, rect))
    }

    /// Runs the Cost-Based Query Optimizer (`CalcQueryOptimizer`) with the default `CostModel`
    /// and returns a full explainable physical execution plan (`explain_text()` / `explain_json()`).
    pub fn explain_calc_plan(&self) -> CalcExecutionPlan {
        self.explain_calc_plan_with_cost_model(CostModel::default())
    }

    /// Runs the Cost-Based Query Optimizer with an explicit CPU/memory trade-off `CostModel`.
    pub fn explain_calc_plan_with_cost_model(&self, cost_model: CostModel) -> CalcExecutionPlan {
        let opt = CalcQueryOptimizer::new(cost_model);
        opt.build_plan(self, &self.asts, &self.dag)
    }

    /// Runs compiler-grade formula diagnostics (unknown function suggestions, arity, volatility,
    /// full-column references, unbalanced parens) across all formulas on `sheet`.
    pub fn diagnose_sheet_formulas(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Vec<(CellAddr, String, Vec<FormulaDiagnostic>)>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let Some(sh) = self.sheet_ref(sid) else {
            return Err(EngineError::SheetNotFound(format!("SheetId({})", sid.0)));
        };
        let mut out = Vec::new();
        if let Some(ext) = sh.extent() {
            for (addr, cell) in
                sh.iter_populated_in_rect(ext.min_row, ext.min_col, ext.max_row, ext.max_col)
            {
                if let Some(ref f) = cell.raw_formula {
                    let diags = diagnose_formula_rich(f);
                    if !diags.is_empty() {
                        out.push((addr, f.clone(), diags));
                    }
                }
            }
        }
        Ok(out)
    }

    /// One-liner convenience export to multi-page PDF 1.7 bytes using system TrueType fonts.
    pub fn to_pdf_bytes(&mut self) -> Result<Vec<u8>, EngineError> {
        let mut fonts = FontRegistry::load_system_defaults();
        self.export_workbook_pdf_with_options(&mut fonts, &PdfExportOptions::default())
    }
}
