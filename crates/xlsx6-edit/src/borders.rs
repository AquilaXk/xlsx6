use xlsx6_grid::{
    BorderEdge, BorderKind, CellAddr, CellRect, ColorSpec, SheetId, StoredCell, StyleId,
    EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Predefined border layout pattern applied across a cell range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BorderPreset {
    NoBorders,
    AllBorders,
    Outline,
    ThickBoxBorder,
    InsideGrid,
    InsideHorizontal,
    InsideVertical,
    TopEdge,
    BottomEdge,
    LeftEdge,
    RightEdge,
    TopAndBottom,
    TopAndThickBottom,
    TopAndDoubleBottom,
}

/// One of the four cardinal edges of a worksheet cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// Returns the spreadsheet visual precedence weight rank for a `BorderKind` when resolving shared borders.
pub fn border_weight_rank(kind: Option<BorderKind>) -> u8 {
    match kind {
        None | Some(BorderKind::None) => 0,
        Some(BorderKind::Dotted) => 1,
        Some(BorderKind::Dashed) => 2,
        Some(BorderKind::Thin) => 3,
        Some(BorderKind::Medium) => 4,
        Some(BorderKind::Thick) => 5,
        Some(BorderKind::Double) => 6,
    }
}

/// Resolves the winning `BorderEdge` between two adjacent cells sharing a border edge.
pub fn resolve_shared_border_edge(a: BorderEdge, b: BorderEdge) -> BorderEdge {
    let ra = border_weight_rank(a.kind);
    let rb = border_weight_rank(b.kind);
    if rb >= ra && rb > 0 {
        b
    } else if ra > 0 {
        a
    } else {
        BorderEdge::default()
    }
}

impl WorkbookEngine {
    fn mutate_cell_border_edge(
        &mut self,
        sid: SheetId,
        addr: CellAddr,
        side: CellSide,
        edge: BorderEdge,
    ) {
        let s_idx = sid.0 as usize;
        let current_cell = self.sheets[s_idx].get(addr).cloned().unwrap_or_default();
        let mut st = self
            .styles
            .resolve_style(current_cell.style)
            .unwrap_or_default();
        match side {
            CellSide::Left => st.border.left = edge,
            CellSide::Right => st.border.right = edge,
            CellSide::Top => st.border.top = edge,
            CellSide::Bottom => st.border.bottom = edge,
        }
        let new_sid = self.styles.intern_style(&st);
        let updated = StoredCell {
            style: new_sid,
            ..current_cell
        };
        self.sheets[s_idx].set_cell(addr, updated);
    }

    fn set_harmonized_edge(
        &mut self,
        sid: SheetId,
        addr: CellAddr,
        side: CellSide,
        edge: BorderEdge,
    ) {
        self.mutate_cell_border_edge(sid, addr, side, edge);
        match side {
            CellSide::Left if addr.col > 1 => {
                let neighbor = CellAddr {
                    row: addr.row,
                    col: addr.col - 1,
                };
                if !self.is_shared_interior_merge_wall(sid, neighbor, addr) {
                    self.mutate_cell_border_edge(sid, neighbor, CellSide::Right, edge);
                }
            }
            CellSide::Right if addr.col < EXCEL_MAX_COLS => {
                let neighbor = CellAddr {
                    row: addr.row,
                    col: addr.col + 1,
                };
                if !self.is_shared_interior_merge_wall(sid, addr, neighbor) {
                    self.mutate_cell_border_edge(sid, neighbor, CellSide::Left, edge);
                }
            }
            CellSide::Top if addr.row > 1 => {
                let neighbor = CellAddr {
                    row: addr.row - 1,
                    col: addr.col,
                };
                if !self.is_shared_interior_merge_wall(sid, neighbor, addr) {
                    self.mutate_cell_border_edge(sid, neighbor, CellSide::Bottom, edge);
                }
            }
            CellSide::Bottom if addr.row < EXCEL_MAX_ROWS => {
                let neighbor = CellAddr {
                    row: addr.row + 1,
                    col: addr.col,
                };
                if !self.is_shared_interior_merge_wall(sid, addr, neighbor) {
                    self.mutate_cell_border_edge(sid, neighbor, CellSide::Top, edge);
                }
            }
            _ => {}
        }
    }

    fn is_shared_interior_merge_wall(&self, sid: SheetId, a: CellAddr, b: CellAddr) -> bool {
        self.sheets[sid.0 as usize]
            .merges
            .iter()
            .any(|m| m.contains(a) && m.contains(b))
    }

    /// Computes the effective rendered `BorderEdge` for `side` of `(sheet, addr)` including neighbor precedence.
    pub fn get_effective_cell_border(
        &self,
        sheet: impl IntoSheetSelector,
        addr: CellAddr,
        side: CellSide,
    ) -> Result<BorderEdge, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let own_sid = sh.get(addr).map(|c| c.style).unwrap_or(StyleId(0));
        let own_st = self.styles.resolve_style(own_sid).unwrap_or_default();
        let own_edge = match side {
            CellSide::Left => own_st.border.left,
            CellSide::Right => own_st.border.right,
            CellSide::Top => own_st.border.top,
            CellSide::Bottom => own_st.border.bottom,
        };

        let neighbor_edge = match side {
            CellSide::Left if addr.col > 1 => {
                let nb = CellAddr {
                    row: addr.row,
                    col: addr.col - 1,
                };
                let nsid = sh.get(nb).map(|c| c.style).unwrap_or(StyleId(0));
                self.styles
                    .resolve_style(nsid)
                    .map(|s| s.border.right)
                    .unwrap_or_default()
            }
            CellSide::Right if addr.col < EXCEL_MAX_COLS => {
                let nb = CellAddr {
                    row: addr.row,
                    col: addr.col + 1,
                };
                let nsid = sh.get(nb).map(|c| c.style).unwrap_or(StyleId(0));
                self.styles
                    .resolve_style(nsid)
                    .map(|s| s.border.left)
                    .unwrap_or_default()
            }
            CellSide::Top if addr.row > 1 => {
                let nb = CellAddr {
                    row: addr.row - 1,
                    col: addr.col,
                };
                let nsid = sh.get(nb).map(|c| c.style).unwrap_or(StyleId(0));
                self.styles
                    .resolve_style(nsid)
                    .map(|s| s.border.bottom)
                    .unwrap_or_default()
            }
            CellSide::Bottom if addr.row < EXCEL_MAX_ROWS => {
                let nb = CellAddr {
                    row: addr.row + 1,
                    col: addr.col,
                };
                let nsid = sh.get(nb).map(|c| c.style).unwrap_or(StyleId(0));
                self.styles
                    .resolve_style(nsid)
                    .map(|s| s.border.top)
                    .unwrap_or_default()
            }
            _ => BorderEdge::default(),
        };

        Ok(resolve_shared_border_edge(own_edge, neighbor_edge))
    }

    /// Applies a `BorderPreset` with the specified `line_kind` and color across `rect`.
    pub fn set_range_border_preset(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        preset: BorderPreset,
        line_kind: BorderKind,
        color: ColorSpec,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let active_edge = BorderEdge {
                kind: if line_kind == BorderKind::None {
                    None
                } else {
                    Some(line_kind)
                },
                color,
            };
            let clear_edge = BorderEdge::default();

            match preset {
                BorderPreset::NoBorders => {
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            eng.set_harmonized_edge(sid, addr, CellSide::Left, clear_edge);
                            eng.set_harmonized_edge(sid, addr, CellSide::Right, clear_edge);
                            eng.set_harmonized_edge(sid, addr, CellSide::Top, clear_edge);
                            eng.set_harmonized_edge(sid, addr, CellSide::Bottom, clear_edge);
                        }
                    }
                }
                BorderPreset::AllBorders => {
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let addr = CellAddr { row: r, col: c };
                            if c == rect.min_col
                                || !eng.is_shared_interior_merge_wall(
                                    sid,
                                    CellAddr { row: r, col: c - 1 },
                                    addr,
                                )
                            {
                                eng.set_harmonized_edge(sid, addr, CellSide::Left, active_edge);
                            }
                            if c == rect.max_col
                                || !eng.is_shared_interior_merge_wall(
                                    sid,
                                    addr,
                                    CellAddr { row: r, col: c + 1 },
                                )
                            {
                                eng.set_harmonized_edge(sid, addr, CellSide::Right, active_edge);
                            }
                            if r == rect.min_row
                                || !eng.is_shared_interior_merge_wall(
                                    sid,
                                    CellAddr { row: r - 1, col: c },
                                    addr,
                                )
                            {
                                eng.set_harmonized_edge(sid, addr, CellSide::Top, active_edge);
                            }
                            if r == rect.max_row
                                || !eng.is_shared_interior_merge_wall(
                                    sid,
                                    addr,
                                    CellAddr { row: r + 1, col: c },
                                )
                            {
                                eng.set_harmonized_edge(sid, addr, CellSide::Bottom, active_edge);
                            }
                        }
                    }
                }
                BorderPreset::Outline | BorderPreset::ThickBoxBorder => {
                    let eff_edge = if preset == BorderPreset::ThickBoxBorder {
                        BorderEdge {
                            kind: Some(BorderKind::Thick),
                            color,
                        }
                    } else {
                        active_edge
                    };
                    for c in rect.min_col..=rect.max_col {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: rect.min_row,
                                col: c,
                            },
                            CellSide::Top,
                            eff_edge,
                        );
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: rect.max_row,
                                col: c,
                            },
                            CellSide::Bottom,
                            eff_edge,
                        );
                    }
                    for r in rect.min_row..=rect.max_row {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: r,
                                col: rect.min_col,
                            },
                            CellSide::Left,
                            eff_edge,
                        );
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: r,
                                col: rect.max_col,
                            },
                            CellSide::Right,
                            eff_edge,
                        );
                    }
                }
                BorderPreset::InsideGrid => {
                    for r in rect.min_row..rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let top_cell = CellAddr { row: r, col: c };
                            let bot_cell = CellAddr { row: r + 1, col: c };
                            if !eng.is_shared_interior_merge_wall(sid, top_cell, bot_cell) {
                                eng.set_harmonized_edge(
                                    sid,
                                    top_cell,
                                    CellSide::Bottom,
                                    active_edge,
                                );
                            }
                        }
                    }
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..rect.max_col {
                            let left_cell = CellAddr { row: r, col: c };
                            let right_cell = CellAddr { row: r, col: c + 1 };
                            if !eng.is_shared_interior_merge_wall(sid, left_cell, right_cell) {
                                eng.set_harmonized_edge(
                                    sid,
                                    left_cell,
                                    CellSide::Right,
                                    active_edge,
                                );
                            }
                        }
                    }
                }
                BorderPreset::InsideHorizontal => {
                    for r in rect.min_row..rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            let top_cell = CellAddr { row: r, col: c };
                            let bot_cell = CellAddr { row: r + 1, col: c };
                            if !eng.is_shared_interior_merge_wall(sid, top_cell, bot_cell) {
                                eng.set_harmonized_edge(
                                    sid,
                                    top_cell,
                                    CellSide::Bottom,
                                    active_edge,
                                );
                            }
                        }
                    }
                }
                BorderPreset::InsideVertical => {
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..rect.max_col {
                            let left_cell = CellAddr { row: r, col: c };
                            let right_cell = CellAddr { row: r, col: c + 1 };
                            if !eng.is_shared_interior_merge_wall(sid, left_cell, right_cell) {
                                eng.set_harmonized_edge(
                                    sid,
                                    left_cell,
                                    CellSide::Right,
                                    active_edge,
                                );
                            }
                        }
                    }
                }
                BorderPreset::TopEdge => {
                    for c in rect.min_col..=rect.max_col {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: rect.min_row,
                                col: c,
                            },
                            CellSide::Top,
                            active_edge,
                        );
                    }
                }
                BorderPreset::BottomEdge => {
                    for c in rect.min_col..=rect.max_col {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: rect.max_row,
                                col: c,
                            },
                            CellSide::Bottom,
                            active_edge,
                        );
                    }
                }
                BorderPreset::LeftEdge => {
                    for r in rect.min_row..=rect.max_row {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: r,
                                col: rect.min_col,
                            },
                            CellSide::Left,
                            active_edge,
                        );
                    }
                }
                BorderPreset::RightEdge => {
                    for r in rect.min_row..=rect.max_row {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: r,
                                col: rect.max_col,
                            },
                            CellSide::Right,
                            active_edge,
                        );
                    }
                }
                BorderPreset::TopAndBottom
                | BorderPreset::TopAndThickBottom
                | BorderPreset::TopAndDoubleBottom => {
                    let top_e = BorderEdge {
                        kind: Some(BorderKind::Thin),
                        color,
                    };
                    let bot_kind = match preset {
                        BorderPreset::TopAndThickBottom => BorderKind::Thick,
                        BorderPreset::TopAndDoubleBottom => BorderKind::Double,
                        _ => BorderKind::Thin,
                    };
                    let bot_e = BorderEdge {
                        kind: Some(bot_kind),
                        color,
                    };
                    for c in rect.min_col..=rect.max_col {
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: rect.min_row,
                                col: c,
                            },
                            CellSide::Top,
                            top_e,
                        );
                        eng.set_harmonized_edge(
                            sid,
                            CellAddr {
                                row: rect.max_row,
                                col: c,
                            },
                            CellSide::Bottom,
                            bot_e,
                        );
                    }
                }
            }
            Ok(())
        })
    }

    /// Removes all merged cell regions intersecting `rect` and returns how many merges were removed.
    pub fn unmerge_range(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let before = eng.sheets[sid.0 as usize].merges.len();
            eng.sheets[sid.0 as usize]
                .merges
                .retain(|m| !m.intersects(rect));
            Ok(before - eng.sheets[sid.0 as usize].merges.len())
        })
    }

    /// Merges each row in `rect` horizontally into its own single-row merged region.
    pub fn merge_across(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<usize, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if rect.min_col == rect.max_col {
            return Ok(0);
        }
        for r in rect.min_row..=rect.max_row {
            let row_rect = CellRect {
                min_row: r,
                min_col: rect.min_col,
                max_row: r,
                max_col: rect.max_col,
            };
            if let Some(&existing) = self.sheets[sid.0 as usize]
                .merges
                .iter()
                .find(|m| m.intersects(row_rect))
            {
                return Err(EngineError::OverlappingMerge(existing));
            }
        }
        self.run_checkpointed_edit(|eng| {
            let mut added = 0usize;
            for r in rect.min_row..=rect.max_row {
                let row_rect = CellRect {
                    min_row: r,
                    min_col: rect.min_col,
                    max_row: r,
                    max_col: rect.max_col,
                };
                if eng.sheets[sid.0 as usize].add_merge(row_rect) {
                    for c in (rect.min_col + 1)..=rect.max_col {
                        let sub = xlsx6_grid::CellAddr { row: r, col: c };
                        if let Some(mut existing) = eng.sheets[sid.0 as usize].get(sub).cloned() {
                            existing.value = xlsx6_grid::CellValue::Blank;
                            existing.raw_formula = None;
                            eng.sheets[sid.0 as usize].set_cell(sub, existing);
                        }
                    }
                    added += 1;
                }
            }
            if added > 0 {
                eng.rebuild_all_formula_bindings_and_recalc();
            }
            Ok(added)
        })
    }
}
