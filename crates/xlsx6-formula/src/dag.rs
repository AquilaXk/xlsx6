#![allow(clippy::type_complexity)]
use crate::ast::{Expr, SheetQual};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use xlsx6_grid::{CellAddr, CellRect, PackedCoord, SheetId, TableSpec, EXCEL_MAX_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionSubscription {
    pub sheet: SheetId,
    pub rect: CellRect,
}

/// Region-indexed dependency DAG separating point precedents from column-partitioned range watchers.
/// Prevents `O(N^2)` edge blowup when thousands of formulas aggregate wide ranges (`=SUM($A$1:$A$50000)`).
#[derive(Debug, Default, Clone)]
pub struct DepGraph {
    formula_nodes: HashSet<PackedCoord>,
    point_precedents: HashMap<PackedCoord, Vec<PackedCoord>>,
    point_dependents: HashMap<PackedCoord, Vec<PackedCoord>>,
    region_precedents: HashMap<PackedCoord, Vec<RegionSubscription>>,
    col_watchers: HashMap<(SheetId, u16), Vec<(u32, u32, PackedCoord)>>,
    row_watchers: HashMap<(SheetId, u32), Vec<(u16, u16, PackedCoord)>>,
    wide_watchers: HashMap<SheetId, Vec<(CellRect, PackedCoord)>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecalcSchedule {
    pub ordered: Vec<PackedCoord>,
    pub cyclic: BTreeSet<PackedCoord>,
}

impl DepGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear_target(&mut self, target: PackedCoord) {
        let target = target.without_anchors();
        self.formula_nodes.remove(&target);
        if let Some(old_pts) = self.point_precedents.remove(&target) {
            for pt in old_pts {
                if let Some(deps) = self.point_dependents.get_mut(&pt) {
                    deps.retain(|&d| d != target);
                    if deps.is_empty() {
                        self.point_dependents.remove(&pt);
                    }
                }
            }
        }
        if let Some(old_regs) = self.region_precedents.remove(&target) {
            for reg in old_regs {
                let col_span = reg.rect.max_col.saturating_sub(reg.rect.min_col);
                let row_span = reg.rect.max_row.saturating_sub(reg.rect.min_row);
                if col_span > 64 {
                    if row_span <= 64 {
                        for row in reg.rect.min_row..=reg.rect.max_row {
                            if let Some(list) = self.row_watchers.get_mut(&(reg.sheet, row)) {
                                list.retain(|&(_, _, t)| t != target);
                                if list.is_empty() {
                                    self.row_watchers.remove(&(reg.sheet, row));
                                }
                            }
                        }
                    } else if let Some(list) = self.wide_watchers.get_mut(&reg.sheet) {
                        list.retain(|&(_, t)| t != target);
                        if list.is_empty() {
                            self.wide_watchers.remove(&reg.sheet);
                        }
                    }
                } else {
                    for col in reg.rect.min_col..=reg.rect.max_col {
                        if let Some(list) = self.col_watchers.get_mut(&(reg.sheet, col)) {
                            list.retain(|&(_, _, t)| t != target);
                            if list.is_empty() {
                                self.col_watchers.remove(&(reg.sheet, col));
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn bind_expr(
        &mut self,
        target: PackedCoord,
        expr: &Expr,
        resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
        resolve_name: &dyn Fn(&str) -> Option<(SheetId, CellRect)>,
    ) {
        self.bind_expr_with_tables(target, expr, resolve_sheet, resolve_name, &|_, _, _| None);
    }

    pub fn bind_expr_with_tables(
        &mut self,
        target: PackedCoord,
        expr: &Expr,
        resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
        resolve_name: &dyn Fn(&str) -> Option<(SheetId, CellRect)>,
        resolve_table: &dyn Fn(SheetId, CellAddr, Option<&str>) -> Option<TableSpec>,
    ) {
        let target = target.without_anchors();
        self.clear_target(target);
        self.formula_nodes.insert(target);

        let mut points = Vec::new();
        let mut regions = Vec::new();
        extract_refs(
            expr,
            target.sheet(),
            target.addr(),
            resolve_sheet,
            resolve_name,
            resolve_table,
            &mut points,
            &mut regions,
        );

        points.sort_unstable();
        points.dedup();

        for &pt in &points {
            self.point_dependents.entry(pt).or_default().push(target);
        }
        if !points.is_empty() {
            self.point_precedents.insert(target, points);
        }

        for reg in &regions {
            let col_span = reg.rect.max_col.saturating_sub(reg.rect.min_col);
            let row_span = reg.rect.max_row.saturating_sub(reg.rect.min_row);
            if col_span > 64 {
                if row_span <= 64 {
                    for row in reg.rect.min_row..=reg.rect.max_row {
                        self.row_watchers
                            .entry((reg.sheet, row))
                            .or_default()
                            .push((reg.rect.min_col, reg.rect.max_col, target));
                    }
                } else {
                    self.wide_watchers
                        .entry(reg.sheet)
                        .or_default()
                        .push((reg.rect, target));
                }
            } else {
                for col in reg.rect.min_col..=reg.rect.max_col {
                    self.col_watchers
                        .entry((reg.sheet, col))
                        .or_default()
                        .push((reg.rect.min_row, reg.rect.max_row, target));
                }
            }
        }
        if !regions.is_empty() {
            self.region_precedents.insert(target, regions);
        }
    }

    #[inline]
    fn direct_dependents_of(&self, node: PackedCoord, out: &mut Vec<PackedCoord>) {
        let node = node.without_anchors();
        if let Some(deps) = self.point_dependents.get(&node) {
            out.extend(deps.iter().copied());
        }
        let r = node.row();
        let c = node.col();
        let sh = node.sheet();
        if let Some(watchers) = self.col_watchers.get(&(sh, c)) {
            for &(lo, hi, watcher) in watchers {
                if r >= lo && r <= hi {
                    out.push(watcher);
                }
            }
        }
        if let Some(rwatchers) = self.row_watchers.get(&(sh, r)) {
            for &(lo_c, hi_c, watcher) in rwatchers {
                if c >= lo_c && c <= hi_c {
                    out.push(watcher);
                }
            }
        }
        if let Some(wwatchers) = self.wide_watchers.get(&sh) {
            let addr = node.addr();
            for &(rect, watcher) in wwatchers {
                if rect.contains(addr) {
                    out.push(watcher);
                }
            }
        }
    }

    #[inline]
    fn precedes(&self, prec: PackedCoord, dep: PackedCoord) -> bool {
        if let Some(pts) = self.point_precedents.get(&dep) {
            if pts.binary_search(&prec).is_ok() {
                return true;
            }
        }
        if let Some(regs) = self.region_precedents.get(&dep) {
            let sheet = prec.sheet();
            let addr = prec.addr();
            for reg in regs {
                if reg.sheet == sheet && reg.rect.contains(addr) {
                    return true;
                }
            }
        }
        false
    }

    /// Computes minimal topological recalculation schedule reachable from `dirty_roots` via Kahn's algorithm.
    pub fn schedule_from(&self, dirty_roots: &[PackedCoord]) -> RecalcSchedule {
        let mut reachable = BTreeSet::new();
        let mut stack = Vec::with_capacity(dirty_roots.len() * 2);
        for &r in dirty_roots {
            let clean = r.without_anchors();
            stack.push(clean);
            if self.formula_nodes.contains(&clean)
                || self.point_precedents.contains_key(&clean)
                || self.region_precedents.contains_key(&clean)
            {
                reachable.insert(clean);
            }
        }

        let mut scratch = Vec::new();
        while let Some(curr) = stack.pop() {
            scratch.clear();
            self.direct_dependents_of(curr, &mut scratch);
            for &dep in &scratch {
                if reachable.insert(dep) {
                    stack.push(dep);
                }
            }
        }

        let mut in_degree: BTreeMap<PackedCoord, usize> = BTreeMap::new();
        let mut induced_edges: HashMap<PackedCoord, Vec<PackedCoord>> = HashMap::new();

        for &node in &reachable {
            in_degree.insert(node, 0);
        }

        for &u in &reachable {
            scratch.clear();
            self.direct_dependents_of(u, &mut scratch);
            scratch.sort_unstable();
            scratch.dedup();
            for &v in &scratch {
                if reachable.contains(&v) && self.precedes(u, v) {
                    if u == v {
                        *in_degree.entry(v).or_default() += 1;
                    } else {
                        induced_edges.entry(u).or_default().push(v);
                        *in_degree.entry(v).or_default() += 1;
                    }
                }
            }
        }

        let mut ready: BTreeSet<PackedCoord> = in_degree
            .iter()
            .filter_map(|(&n, &d)| if d == 0 { Some(n) } else { None })
            .collect();

        let mut ordered = Vec::with_capacity(reachable.len());
        while let Some(&curr) = ready.iter().next() {
            ready.remove(&curr);
            ordered.push(curr);
            if let Some(children) = induced_edges.get(&curr) {
                for &ch in children {
                    if let Some(deg) = in_degree.get_mut(&ch) {
                        *deg -= 1;
                        if *deg == 0 {
                            ready.insert(ch);
                        }
                    }
                }
            }
        }

        let cyclic: BTreeSet<PackedCoord> = in_degree
            .into_iter()
            .filter_map(|(n, d)| if d > 0 { Some(n) } else { None })
            .collect();

        RecalcSchedule { ordered, cyclic }
    }
}

#[allow(clippy::too_many_arguments)]
fn extract_refs(
    expr: &Expr,
    current_sheet: SheetId,
    caller: CellAddr,
    resolve_sheet: &dyn Fn(&str) -> Option<SheetId>,
    resolve_name: &dyn Fn(&str) -> Option<(SheetId, CellRect)>,
    resolve_table: &dyn Fn(SheetId, CellAddr, Option<&str>) -> Option<TableSpec>,
    points: &mut Vec<PackedCoord>,
    regions: &mut Vec<RegionSubscription>,
) {
    let map_q = |q: &SheetQual| -> Option<SheetId> {
        match q {
            SheetQual::Local => Some(current_sheet),
            SheetQual::Named(s) => resolve_sheet(s),
        }
    };
    let map_q_span = |q: &SheetQual| -> Vec<SheetId> {
        match q {
            SheetQual::Local => vec![current_sheet],
            SheetQual::Named(s) => {
                if let Some(exact) = resolve_sheet(s) {
                    return vec![exact];
                }
                if let Some(colon) = s.find(':') {
                    let s1 = s[..colon].trim_matches('\'');
                    let s2 = s[colon + 1..].trim_matches('\'');
                    if let (Some(id1), Some(id2)) = (resolve_sheet(s1), resolve_sheet(s2)) {
                        let lo = id1.0.min(id2.0);
                        let hi = id1.0.max(id2.0);
                        return (lo..=hi).map(SheetId).collect();
                    }
                }
                Vec::new()
            }
        }
    };

    match expr {
        Expr::Cell(q, a) => {
            for sid in map_q_span(q) {
                points.push(a.addr.pack(sid));
            }
        }
        Expr::Range(q, a, b) => {
            if let Ok(rect) = CellRect::new(a.addr.row, a.addr.col, b.addr.row, b.addr.col) {
                for sid in map_q_span(q) {
                    if rect.cell_area() == 1 {
                        points.push(a.addr.pack(sid));
                    } else {
                        regions.push(RegionSubscription { sheet: sid, rect });
                    }
                }
            }
        }
        Expr::SpillRef(q, a) => {
            if let Some(sid) = map_q(q) {
                points.push(a.addr.pack(sid));
            }
        }
        Expr::FullRowRange(q, r1, r2) => {
            if let Some(sid) = map_q(q) {
                if let Ok(rect) = CellRect::new(*r1, 1, *r2, xlsx6_grid::EXCEL_MAX_COLS) {
                    regions.push(RegionSubscription { sheet: sid, rect });
                }
            }
        }
        Expr::FullColRange(q, c1, c2) => {
            if let Some(sid) = map_q(q) {
                if let Ok(rect) = CellRect::new(1, *c1, EXCEL_MAX_ROWS, *c2) {
                    regions.push(RegionSubscription { sheet: sid, rect });
                }
            }
        }
        Expr::NamedRef(name) => {
            if let Some((sid, rect)) = resolve_name(name) {
                regions.push(RegionSubscription { sheet: sid, rect });
            }
        }
        Expr::Paren(x)
        | Expr::ImplicitIntersect(x)
        | Expr::UnaryNeg(x)
        | Expr::UnaryPlus(x)
        | Expr::Percent(x) => {
            extract_refs(
                x,
                current_sheet,
                caller,
                resolve_sheet,
                resolve_name,
                resolve_table,
                points,
                regions,
            );
        }
        Expr::Binary(_, l, r) | Expr::DynamicRange(l, r) | Expr::RefIntersect(l, r) => {
            extract_refs(
                l,
                current_sheet,
                caller,
                resolve_sheet,
                resolve_name,
                resolve_table,
                points,
                regions,
            );
            extract_refs(
                r,
                current_sheet,
                caller,
                resolve_sheet,
                resolve_name,
                resolve_table,
                points,
                regions,
            );
        }
        Expr::Call(fn_name, args) => {
            if fn_name == "FORMULATEXT" || fn_name == "ISFORMULA" {
                return;
            }
            if fn_name == "CHOOSE" && args.len() >= 2 {
                if let Expr::Number(k) = args[0] {
                    let idx = k.trunc() as isize;
                    if idx >= 1 && (idx as usize) < args.len() {
                        extract_refs(
                            &args[idx as usize],
                            current_sheet,
                            caller,
                            resolve_sheet,
                            resolve_name,
                            resolve_table,
                            points,
                            regions,
                        );
                    }
                    return;
                }
            }
            for arg in args {
                extract_refs(
                    arg,
                    current_sheet,
                    caller,
                    resolve_sheet,
                    resolve_name,
                    resolve_table,
                    points,
                    regions,
                );
            }
        }
        Expr::ArrayLit(rows) => {
            for row in rows {
                for item in row {
                    extract_refs(
                        item,
                        current_sheet,
                        caller,
                        resolve_sheet,
                        resolve_name,
                        resolve_table,
                        points,
                        regions,
                    );
                }
            }
        }
        Expr::Invoke(callee, args) => {
            extract_refs(
                callee,
                current_sheet,
                caller,
                resolve_sheet,
                resolve_name,
                resolve_table,
                points,
                regions,
            );
            for arg in args {
                extract_refs(
                    arg,
                    current_sheet,
                    caller,
                    resolve_sheet,
                    resolve_name,
                    resolve_table,
                    points,
                    regions,
                );
            }
        }
        Expr::TableRef { table, spec } => {
            if let Some(ts) = resolve_table(current_sheet, caller, table.as_deref()) {
                if let Ok((sid, rect)) = ts.resolve_spec(current_sheet, caller, spec) {
                    if rect.cell_area() == 1 {
                        points.push(
                            CellAddr {
                                row: rect.min_row,
                                col: rect.min_col,
                            }
                            .pack(sid),
                        );
                    } else {
                        regions.push(RegionSubscription { sheet: sid, rect });
                    }
                }
            }
        }
        Expr::RefUnion(items) => {
            for it in items {
                extract_refs(
                    it,
                    current_sheet,
                    caller,
                    resolve_sheet,
                    resolve_name,
                    resolve_table,
                    points,
                    regions,
                );
            }
        }
        Expr::Omitted | Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::ErrorLit(_) => {}
    }
}
