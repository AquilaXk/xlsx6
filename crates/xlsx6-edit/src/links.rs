use xlsx6_grid::{
    CellAddr, CellRect, ColorSpec, HyperlinkSpec, HyperlinkTarget, SheetId, StoredCell,
};

use crate::styles_cascade::StylePatch;
use crate::{EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

/// Resolved destination target of an internal workbook hyperlink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedInternalLink {
    CellOrRange { sheet: SheetId, rect: CellRect },
    DefinedFormula { name: String, formula: String },
}

impl WorkbookEngine {
    /// Attaches or replaces a `HyperlinkSpec` on `sheet`, optionally applying standard hyperlink font styling.
    pub fn set_hyperlink(
        &mut self,
        sheet: impl IntoSheetSelector,
        spec: HyperlinkSpec,
        apply_hyperlink_font_style: bool,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let s_idx = sid.0 as usize;
            eng.sheets[s_idx]
                .hyperlinks
                .retain(|existing| !existing.range.intersects(spec.range));

            if let Some(ref disp) = spec.display {
                let top_left = CellAddr {
                    row: spec.range.min_row,
                    col: spec.range.min_col,
                };
                let cur = eng.sheets[s_idx].get(top_left).cloned().unwrap_or_default();
                if cur.raw_formula.is_none() && cur.value.is_blank() {
                    eng.sheets[s_idx].set_cell(
                        top_left,
                        StoredCell {
                            value: xlsx6_grid::CellValue::Text(disp.clone()),
                            ..cur
                        },
                    );
                }
            }

            let target_rect = spec.range;
            eng.sheets[s_idx].hyperlinks.push(spec);

            if apply_hyperlink_font_style {
                let mut patch = StylePatch::new();
                patch.underline = Some(true);
                patch.font_color = Some(ColorSpec::Theme {
                    index: 10,
                    tint_bp: 0,
                });
                eng.apply_style_patch_to_range(sid, target_rect, &patch)?;
            }
            Ok(())
        })
    }

    /// Removes all hyperlinks intersecting `rect` on `sheet` and returns the removed count.
    pub fn remove_hyperlinks_in_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let before = eng.sheets[sid.0 as usize].hyperlinks.len();
            eng.sheets[sid.0 as usize]
                .hyperlinks
                .retain(|h| !h.range.intersects(rect));
            Ok(before - eng.sheets[sid.0 as usize].hyperlinks.len())
        })
    }

    /// Returns the `HyperlinkSpec` covering `(sheet, coord)`, if any.
    pub fn hyperlink_at(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Option<&HyperlinkSpec>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self.sheets[sid.0 as usize]
            .hyperlinks
            .iter()
            .find(|h| h.range.contains(addr)))
    }

    /// Resolves an internal hyperlink location string to a target cell range or defined name.
    pub fn resolve_internal_hyperlink(
        &self,
        current_sheet: impl IntoSheetSelector,
        location: &str,
    ) -> Result<Option<ResolvedInternalLink>, EngineError> {
        let sid = current_sheet.resolve_sheet(self)?;
        let trimmed = location.trim();
        if let Some(bang) = trimmed.find('!') {
            let sh_part = trimmed[..bang].trim().trim_matches('\'').replace("''", "'");
            let rg_part = trimmed[bang + 1..].trim();
            if let Some(pos) = self
                .sheets
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(&sh_part))
            {
                if let Ok(rect) = CellRect::from_a1_range(rg_part) {
                    return Ok(Some(ResolvedInternalLink::CellOrRange {
                        sheet: SheetId(pos as u16),
                        rect,
                    }));
                }
            }
        } else if let Ok(rect) = CellRect::from_a1_range(trimmed) {
            return Ok(Some(ResolvedInternalLink::CellOrRange { sheet: sid, rect }));
        }

        let upper = trimmed.to_ascii_uppercase();
        if let Some(&(tsid, rect)) = self
            .defined_ranges
            .get(&(Some(sid), upper.clone()))
            .or_else(|| self.defined_ranges.get(&(None, upper.clone())))
        {
            return Ok(Some(ResolvedInternalLink::CellOrRange {
                sheet: tsid,
                rect,
            }));
        }
        if let Some(f) = self
            .defined_formulas
            .get(&(Some(sid), upper.clone()))
            .or_else(|| self.defined_formulas.get(&(None, upper)))
        {
            return Ok(Some(ResolvedInternalLink::DefinedFormula {
                name: trimmed.to_owned(),
                formula: f.clone(),
            }));
        }

        let _ = HyperlinkTarget::InternalLocation(String::new());
        Ok(None)
    }
}
