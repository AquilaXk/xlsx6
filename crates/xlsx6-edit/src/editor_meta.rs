use std::collections::{BTreeMap, HashMap};

use xlsx6_grid::{
    displace_rect_grid, displace_sqref, CellAddr, GridRectAction, SheetId, StyleId, EXCEL_MAX_COLS,
    EXCEL_MAX_ROWS,
};

use crate::goal_seek_stats::ScenarioSpec;
use crate::named_styles::NamedCellStyleEntry;
use crate::ooxml_standard_parts::{DataTableFormulaSpec, IgnoredErrorEntry, WatchWindowEntry};
use crate::outline_print::{SheetOutlineSpec, SheetPrintLayoutSpec};
use crate::pivot_engine::{PivotSlicerSpec, PivotTableSpec};
use crate::protection_audit::{CellProtectionFlags, SheetProtectionSpec, WorkbookProtectionSpec};
use crate::sparklines_charts::{ChartSpec, SparklineGroupSpec};
use crate::validation_notes::{CellNote, DataValidationRule};

/// Sidecar workbook metadata storing named styles, outlines, print layouts, protections, charts, pivots, and notes.
#[derive(Debug, Clone, Default)]
pub struct EditorMetadata {
    pub custom_named_styles: BTreeMap<String, NamedCellStyleEntry>,
    pub sheet_outlines: BTreeMap<SheetId, SheetOutlineSpec>,
    pub print_layouts: BTreeMap<SheetId, SheetPrintLayoutSpec>,
    pub row_default_styles: HashMap<(SheetId, u32), StyleId>,
    pub col_default_styles: HashMap<(SheetId, u16), StyleId>,
    pub data_validations: BTreeMap<SheetId, Vec<DataValidationRule>>,
    pub cell_notes: BTreeMap<(SheetId, CellAddr), CellNote>,
    pub sheet_protections: BTreeMap<SheetId, SheetProtectionSpec>,
    pub cell_protection_flags: BTreeMap<(SheetId, CellAddr), CellProtectionFlags>,
    pub workbook_protection: WorkbookProtectionSpec,
    pub scenarios: BTreeMap<String, ScenarioSpec>,
    pub pivot_tables: BTreeMap<String, PivotTableSpec>,
    pub pivot_slicers: BTreeMap<String, PivotSlicerSpec>,
    pub sparkline_groups: BTreeMap<SheetId, Vec<SparklineGroupSpec>>,
    pub charts: BTreeMap<String, ChartSpec>,
    pub ignored_errors: BTreeMap<SheetId, Vec<IgnoredErrorEntry>>,
    pub watch_entries: Vec<WatchWindowEntry>,
    pub data_tables: BTreeMap<(SheetId, CellAddr), DataTableFormulaSpec>,
}

impl EditorMetadata {
    /// Clones all per-sheet metadata entries from `src` to `dst` when duplicating a sheet.
    pub fn clone_sheet_metadata(&mut self, src: SheetId, dst: SheetId) {
        if let Some(o) = self.sheet_outlines.get(&src).cloned() {
            self.sheet_outlines.insert(dst, o);
        }
        if let Some(p) = self.print_layouts.get(&src).cloned() {
            self.print_layouts.insert(dst, p);
        }
        let row_defs: Vec<(u32, StyleId)> = self
            .row_default_styles
            .iter()
            .filter_map(|(&(s, r), &st)| if s == src { Some((r, st)) } else { None })
            .collect();
        for (r, st) in row_defs {
            self.row_default_styles.insert((dst, r), st);
        }
        let col_defs: Vec<(u16, StyleId)> = self
            .col_default_styles
            .iter()
            .filter_map(|(&(s, c), &st)| if s == src { Some((c, st)) } else { None })
            .collect();
        for (c, st) in col_defs {
            self.col_default_styles.insert((dst, c), st);
        }
        if let Some(dv) = self.data_validations.get(&src).cloned() {
            self.data_validations.insert(dst, dv);
        }
        let notes: Vec<(CellAddr, CellNote)> = self
            .cell_notes
            .iter()
            .filter_map(|(&(s, a), n)| if s == src { Some((a, n.clone())) } else { None })
            .collect();
        for (a, n) in notes {
            self.cell_notes.insert((dst, a), n);
        }
        if let Some(sp) = self.sheet_protections.get(&src).cloned() {
            self.sheet_protections.insert(dst, sp);
        }
        let pflags: Vec<(CellAddr, CellProtectionFlags)> = self
            .cell_protection_flags
            .iter()
            .filter_map(|(&(s, a), &fl)| if s == src { Some((a, fl)) } else { None })
            .collect();
        for (a, fl) in pflags {
            self.cell_protection_flags.insert((dst, a), fl);
        }
        if let Some(sg) = self.sparkline_groups.get(&src).cloned() {
            self.sparkline_groups.insert(dst, sg);
        }
        if let Some(ie) = self.ignored_errors.get(&src).cloned() {
            self.ignored_errors.insert(dst, ie);
        }
    }

    /// Shifts all row-indexed metadata on `sid` after inserting or deleting `count` rows at `at_row`.
    pub fn displace_rows(&mut self, sid: SheetId, at_row: u32, count: u32, insert: bool) {
        if count == 0 {
            return;
        }
        let mut next_row_styles = HashMap::with_capacity(self.row_default_styles.len());
        for ((s, r), st) in self.row_default_styles.drain() {
            if s != sid {
                next_row_styles.insert((s, r), st);
                continue;
            }
            if insert {
                if r >= at_row {
                    let nr = r.saturating_add(count);
                    if nr <= EXCEL_MAX_ROWS {
                        next_row_styles.insert((s, nr), st);
                    }
                } else {
                    next_row_styles.insert((s, r), st);
                }
            } else {
                let del_end = at_row.saturating_add(count).saturating_sub(1);
                if r < at_row {
                    next_row_styles.insert((s, r), st);
                } else if r > del_end {
                    next_row_styles.insert((s, r - count), st);
                }
            }
        }
        self.row_default_styles = next_row_styles;

        if let Some(outline) = self.sheet_outlines.get_mut(&sid) {
            let mut next_levels = BTreeMap::new();
            for (&r, &lv) in &outline.row_levels {
                if insert {
                    let nr = if r >= at_row {
                        r.saturating_add(count)
                    } else {
                        r
                    };
                    if nr <= EXCEL_MAX_ROWS {
                        next_levels.insert(nr, lv);
                    }
                } else {
                    let del_end = at_row.saturating_add(count).saturating_sub(1);
                    if r < at_row {
                        next_levels.insert(r, lv);
                    } else if r > del_end {
                        next_levels.insert(r - count, lv);
                    }
                }
            }
            outline.row_levels = next_levels;

            let mut next_collapsed = BTreeMap::new();
            for (&r, &c) in &outline.row_collapsed {
                if insert {
                    let nr = if r >= at_row {
                        r.saturating_add(count)
                    } else {
                        r
                    };
                    if nr <= EXCEL_MAX_ROWS {
                        next_collapsed.insert(nr, c);
                    }
                } else {
                    let del_end = at_row.saturating_add(count).saturating_sub(1);
                    if r < at_row {
                        next_collapsed.insert(r, c);
                    } else if r > del_end {
                        next_collapsed.insert(r - count, c);
                    }
                }
            }
            outline.row_collapsed = next_collapsed;
        }

        if let Some(pl) = self.print_layouts.get_mut(&sid) {
            if let Some(pa) = pl.print_area {
                let act = if insert {
                    GridRectAction::InsertRows { at_row, count }
                } else {
                    GridRectAction::DeleteRows { at_row, count }
                };
                pl.print_area = displace_rect_grid(pa, act);
            }
            let mut next_breaks = Vec::with_capacity(pl.manual_row_breaks.len());
            for &br in &pl.manual_row_breaks {
                if insert {
                    let nbr = if br >= at_row {
                        br.saturating_add(count)
                    } else {
                        br
                    };
                    if nbr <= EXCEL_MAX_ROWS {
                        next_breaks.push(nbr);
                    }
                } else {
                    let del_end = at_row.saturating_add(count).saturating_sub(1);
                    if br < at_row {
                        next_breaks.push(br);
                    } else if br > del_end {
                        next_breaks.push(br - count);
                    }
                }
            }
            next_breaks.sort_unstable();
            next_breaks.dedup();
            pl.manual_row_breaks = next_breaks;
        }

        if let Some(rules) = self.data_validations.get_mut(&sid) {
            let mut kept = Vec::with_capacity(rules.len());
            for mut rule in rules.drain(..) {
                let act = if insert {
                    GridRectAction::InsertRows { at_row, count }
                } else {
                    GridRectAction::DeleteRows { at_row, count }
                };
                if let Some(sq) = displace_sqref(&rule.sqref, act) {
                    rule.sqref = sq;
                    kept.push(rule);
                }
            }
            *rules = kept;
        }

        let old_pflags = std::mem::take(&mut self.cell_protection_flags);
        for ((s, addr), pf) in old_pflags {
            if s != sid {
                self.cell_protection_flags.insert((s, addr), pf);
                continue;
            }
            if insert {
                let nr = if addr.row >= at_row {
                    addr.row.saturating_add(count)
                } else {
                    addr.row
                };
                if nr <= EXCEL_MAX_ROWS {
                    self.cell_protection_flags.insert(
                        (
                            s,
                            CellAddr {
                                row: nr,
                                col: addr.col,
                            },
                        ),
                        pf,
                    );
                }
            } else {
                let del_end = at_row.saturating_add(count).saturating_sub(1);
                if addr.row < at_row {
                    self.cell_protection_flags.insert((s, addr), pf);
                } else if addr.row > del_end {
                    self.cell_protection_flags.insert(
                        (
                            s,
                            CellAddr {
                                row: addr.row - count,
                                col: addr.col,
                            },
                        ),
                        pf,
                    );
                }
            }
        }

        let old_notes = std::mem::take(&mut self.cell_notes);
        for ((s, addr), note) in old_notes {
            if s != sid {
                self.cell_notes.insert((s, addr), note);
                continue;
            }
            if insert {
                let nr = if addr.row >= at_row {
                    addr.row.saturating_add(count)
                } else {
                    addr.row
                };
                if nr <= EXCEL_MAX_ROWS {
                    self.cell_notes.insert(
                        (
                            s,
                            CellAddr {
                                row: nr,
                                col: addr.col,
                            },
                        ),
                        note,
                    );
                }
            } else {
                let del_end = at_row.saturating_add(count).saturating_sub(1);
                if addr.row < at_row {
                    self.cell_notes.insert((s, addr), note);
                } else if addr.row > del_end {
                    self.cell_notes.insert(
                        (
                            s,
                            CellAddr {
                                row: addr.row - count,
                                col: addr.col,
                            },
                        ),
                        note,
                    );
                }
            }
        }
    }

    /// Shifts all column-indexed metadata on `sid` after inserting or deleting `count` columns at `at_col`.
    pub fn displace_cols(&mut self, sid: SheetId, at_col: u16, count: u16, insert: bool) {
        if count == 0 {
            return;
        }
        let mut next_col_styles = HashMap::with_capacity(self.col_default_styles.len());
        for ((s, c), st) in self.col_default_styles.drain() {
            if s != sid {
                next_col_styles.insert((s, c), st);
                continue;
            }
            if insert {
                if c >= at_col {
                    let nc = c.saturating_add(count);
                    if nc <= EXCEL_MAX_COLS {
                        next_col_styles.insert((s, nc), st);
                    }
                } else {
                    next_col_styles.insert((s, c), st);
                }
            } else {
                let del_end = at_col.saturating_add(count).saturating_sub(1);
                if c < at_col {
                    next_col_styles.insert((s, c), st);
                } else if c > del_end {
                    next_col_styles.insert((s, c - count), st);
                }
            }
        }
        self.col_default_styles = next_col_styles;

        if let Some(outline) = self.sheet_outlines.get_mut(&sid) {
            let mut next_levels = BTreeMap::new();
            for (&c, &lv) in &outline.col_levels {
                if insert {
                    let nc = if c >= at_col {
                        c.saturating_add(count)
                    } else {
                        c
                    };
                    if nc <= EXCEL_MAX_COLS {
                        next_levels.insert(nc, lv);
                    }
                } else {
                    let del_end = at_col.saturating_add(count).saturating_sub(1);
                    if c < at_col {
                        next_levels.insert(c, lv);
                    } else if c > del_end {
                        next_levels.insert(c - count, lv);
                    }
                }
            }
            outline.col_levels = next_levels;

            let mut next_collapsed = BTreeMap::new();
            for (&c, &fl) in &outline.col_collapsed {
                if insert {
                    let nc = if c >= at_col {
                        c.saturating_add(count)
                    } else {
                        c
                    };
                    if nc <= EXCEL_MAX_COLS {
                        next_collapsed.insert(nc, fl);
                    }
                } else {
                    let del_end = at_col.saturating_add(count).saturating_sub(1);
                    if c < at_col {
                        next_collapsed.insert(c, fl);
                    } else if c > del_end {
                        next_collapsed.insert(c - count, fl);
                    }
                }
            }
            outline.col_collapsed = next_collapsed;
        }

        if let Some(pl) = self.print_layouts.get_mut(&sid) {
            if let Some(pa) = pl.print_area {
                let act = if insert {
                    GridRectAction::InsertCols { at_col, count }
                } else {
                    GridRectAction::DeleteCols { at_col, count }
                };
                pl.print_area = displace_rect_grid(pa, act);
            }
            let mut next_breaks = Vec::with_capacity(pl.manual_col_breaks.len());
            for &bc in &pl.manual_col_breaks {
                if insert {
                    let nbc = if bc >= at_col {
                        bc.saturating_add(count)
                    } else {
                        bc
                    };
                    if nbc <= EXCEL_MAX_COLS {
                        next_breaks.push(nbc);
                    }
                } else {
                    let del_end = at_col.saturating_add(count).saturating_sub(1);
                    if bc < at_col {
                        next_breaks.push(bc);
                    } else if bc > del_end {
                        next_breaks.push(bc - count);
                    }
                }
            }
            next_breaks.sort_unstable();
            next_breaks.dedup();
            pl.manual_col_breaks = next_breaks;
        }

        if let Some(rules) = self.data_validations.get_mut(&sid) {
            let mut kept = Vec::with_capacity(rules.len());
            for mut rule in rules.drain(..) {
                let act = if insert {
                    GridRectAction::InsertCols { at_col, count }
                } else {
                    GridRectAction::DeleteCols { at_col, count }
                };
                if let Some(sq) = displace_sqref(&rule.sqref, act) {
                    rule.sqref = sq;
                    kept.push(rule);
                }
            }
            *rules = kept;
        }

        let old_pflags = std::mem::take(&mut self.cell_protection_flags);
        for ((s, addr), pf) in old_pflags {
            if s != sid {
                self.cell_protection_flags.insert((s, addr), pf);
                continue;
            }
            if insert {
                let nc = if addr.col >= at_col {
                    addr.col.saturating_add(count)
                } else {
                    addr.col
                };
                if nc <= EXCEL_MAX_COLS {
                    self.cell_protection_flags.insert(
                        (
                            s,
                            CellAddr {
                                row: addr.row,
                                col: nc,
                            },
                        ),
                        pf,
                    );
                }
            } else {
                let del_end = at_col.saturating_add(count).saturating_sub(1);
                if addr.col < at_col {
                    self.cell_protection_flags.insert((s, addr), pf);
                } else if addr.col > del_end {
                    self.cell_protection_flags.insert(
                        (
                            s,
                            CellAddr {
                                row: addr.row,
                                col: addr.col - count,
                            },
                        ),
                        pf,
                    );
                }
            }
        }

        let old_notes = std::mem::take(&mut self.cell_notes);
        for ((s, addr), note) in old_notes {
            if s != sid {
                self.cell_notes.insert((s, addr), note);
                continue;
            }
            if insert {
                let nc = if addr.col >= at_col {
                    addr.col.saturating_add(count)
                } else {
                    addr.col
                };
                if nc <= EXCEL_MAX_COLS {
                    self.cell_notes.insert(
                        (
                            s,
                            CellAddr {
                                row: addr.row,
                                col: nc,
                            },
                        ),
                        note,
                    );
                }
            } else {
                let del_end = at_col.saturating_add(count).saturating_sub(1);
                if addr.col < at_col {
                    self.cell_notes.insert((s, addr), note);
                } else if addr.col > del_end {
                    self.cell_notes.insert(
                        (
                            s,
                            CellAddr {
                                row: addr.row,
                                col: addr.col - count,
                            },
                        ),
                        note,
                    );
                }
            }
        }
    }

    /// Removes metadata owned by `deleted` and decrements higher `SheetId` indices accordingly.
    pub fn remove_and_shift_sheet(&mut self, deleted: SheetId) {
        let map_opt = |s: SheetId| -> Option<SheetId> {
            if s == deleted {
                None
            } else if s.0 > deleted.0 {
                Some(SheetId(s.0 - 1))
            } else {
                Some(s)
            }
        };

        let old_outlines = std::mem::take(&mut self.sheet_outlines);
        for (s, v) in old_outlines {
            if let Some(ns) = map_opt(s) {
                self.sheet_outlines.insert(ns, v);
            }
        }

        let old_prints = std::mem::take(&mut self.print_layouts);
        for (s, v) in old_prints {
            if let Some(ns) = map_opt(s) {
                self.print_layouts.insert(ns, v);
            }
        }

        let old_rows = std::mem::take(&mut self.row_default_styles);
        for ((s, r), v) in old_rows {
            if let Some(ns) = map_opt(s) {
                self.row_default_styles.insert((ns, r), v);
            }
        }

        let old_cols = std::mem::take(&mut self.col_default_styles);
        for ((s, c), v) in old_cols {
            if let Some(ns) = map_opt(s) {
                self.col_default_styles.insert((ns, c), v);
            }
        }

        let old_dvs = std::mem::take(&mut self.data_validations);
        for (s, v) in old_dvs {
            if let Some(ns) = map_opt(s) {
                self.data_validations.insert(ns, v);
            }
        }

        let old_notes = std::mem::take(&mut self.cell_notes);
        for ((s, addr), v) in old_notes {
            if let Some(ns) = map_opt(s) {
                self.cell_notes.insert((ns, addr), v);
            }
        }
        let old_prots = std::mem::take(&mut self.sheet_protections);
        for (s, v) in old_prots {
            if let Some(ns) = map_opt(s) {
                self.sheet_protections.insert(ns, v);
            }
        }
        let old_pflags = std::mem::take(&mut self.cell_protection_flags);
        for ((s, addr), v) in old_pflags {
            if let Some(ns) = map_opt(s) {
                self.cell_protection_flags.insert((ns, addr), v);
            }
        }
        let old_sparks = std::mem::take(&mut self.sparkline_groups);
        for (s, v) in old_sparks {
            if let Some(ns) = map_opt(s) {
                self.sparkline_groups.insert(ns, v);
            }
        }
        let old_charts = std::mem::take(&mut self.charts);
        for (id, mut ch) in old_charts {
            if let Some(ns) = map_opt(ch.anchor_sheet) {
                ch.anchor_sheet = ns;
                self.charts.insert(id, ch);
            }
        }
        let old_ie = std::mem::take(&mut self.ignored_errors);
        for (s, v) in old_ie {
            if let Some(ns) = map_opt(s) {
                self.ignored_errors.insert(ns, v);
            }
        }
        let old_dt = std::mem::take(&mut self.data_tables);
        for ((s, addr), v) in old_dt {
            if let Some(ns) = map_opt(s) {
                self.data_tables.insert((ns, addr), v);
            }
        }
    }

    /// Remaps all `SheetId` keys and references stored in metadata using `map_fn`.
    pub fn remap_sheets(&mut self, map_fn: &dyn Fn(SheetId) -> SheetId) {
        let old_outlines = std::mem::take(&mut self.sheet_outlines);
        for (s, v) in old_outlines {
            self.sheet_outlines.insert(map_fn(s), v);
        }

        let old_prints = std::mem::take(&mut self.print_layouts);
        for (s, v) in old_prints {
            self.print_layouts.insert(map_fn(s), v);
        }

        let old_rows = std::mem::take(&mut self.row_default_styles);
        for ((s, r), v) in old_rows {
            self.row_default_styles.insert((map_fn(s), r), v);
        }

        let old_cols = std::mem::take(&mut self.col_default_styles);
        for ((s, c), v) in old_cols {
            self.col_default_styles.insert((map_fn(s), c), v);
        }

        let old_dvs = std::mem::take(&mut self.data_validations);
        for (s, v) in old_dvs {
            self.data_validations.insert(map_fn(s), v);
        }

        let old_notes = std::mem::take(&mut self.cell_notes);
        for ((s, addr), v) in old_notes {
            self.cell_notes.insert((map_fn(s), addr), v);
        }
        let old_prots = std::mem::take(&mut self.sheet_protections);
        for (s, v) in old_prots {
            self.sheet_protections.insert(map_fn(s), v);
        }
        let old_pflags = std::mem::take(&mut self.cell_protection_flags);
        for ((s, addr), v) in old_pflags {
            self.cell_protection_flags.insert((map_fn(s), addr), v);
        }
    }
}
