use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use xlsx6_formula::{
    evaluate_cell_with_mode, parse_formula, stringify_formula_a1, EvalOutput, Expr,
    FormulaEvalMode, QueryPlanContext, SheetQual, WorkbookView,
};
use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId};

use crate::{EngineError, IntoCellCoord, IntoSheetSelector, WorkbookEngine};

use super::{
    ecma376_agile_sha256_password_digest, ecma376_legacy_password_hash, AuditCellRef,
    CellProtectionFlags, FormulaStepEvalNode, SheetProtectionSpec, WorkbookAuditIssue,
    WorkbookAuditIssueKind, WorkbookHealthReport, WorkbookProtectionSpec,
};

type CellAdjacencyMap = BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>>;

fn collect_direct_expr_refs(
    expr: &Expr,
    host_sheet: SheetId,
    wb: &WorkbookEngine,
    out: &mut BTreeSet<(SheetId, CellAddr)>,
) {
    let resolve_q = |q: &SheetQual| -> Option<SheetId> {
        match q {
            SheetQual::Local => Some(host_sheet),
            SheetQual::Named(nm) => wb.sheet_id_by_name(nm),
        }
    };

    match expr {
        Expr::Cell(q, a) => {
            if let Some(sid) = resolve_q(q) {
                out.insert((sid, a.addr));
            }
        }
        Expr::SpillRef(q, a) => {
            if let Some(sid) = resolve_q(q) {
                if let Some(sp) = wb.spill_rect_of(sid, a.addr) {
                    for r in sp.min_row..=sp.max_row {
                        for c in sp.min_col..=sp.max_col {
                            out.insert((sid, CellAddr { row: r, col: c }));
                        }
                    }
                } else {
                    out.insert((sid, a.addr));
                }
            }
        }
        Expr::Range(q, a1, a2) => {
            if let Some(sid) = resolve_q(q) {
                let rect = CellRect::from_addrs(a1.addr, a2.addr);
                if rect.cell_area() <= 16_384 {
                    for r in rect.min_row..=rect.max_row {
                        for c in rect.min_col..=rect.max_col {
                            out.insert((sid, CellAddr { row: r, col: c }));
                        }
                    }
                } else if let Some(sh) = wb.sheet(sid) {
                    for (r, cells) in sh.iter_all_rows() {
                        if r >= rect.min_row && r <= rect.max_row {
                            for (c, _) in cells {
                                if c >= rect.min_col && c <= rect.max_col {
                                    out.insert((sid, CellAddr { row: r, col: c }));
                                }
                            }
                        }
                    }
                }
            }
        }
        Expr::FullColRange(q, c1, c2) => {
            if let Some(sid) = resolve_q(q) {
                let lo = (*c1).min(*c2);
                let hi = (*c1).max(*c2);
                if let Some(sh) = wb.sheet(sid) {
                    for (r, cells) in sh.iter_all_rows() {
                        for (c, _) in cells {
                            if c >= lo && c <= hi {
                                out.insert((sid, CellAddr { row: r, col: c }));
                            }
                        }
                    }
                }
            }
        }
        Expr::FullRowRange(q, r1, r2) => {
            if let Some(sid) = resolve_q(q) {
                let lo = (*r1).min(*r2);
                let hi = (*r1).max(*r2);
                if let Some(sh) = wb.sheet(sid) {
                    for (r, cells) in sh.iter_all_rows() {
                        if r >= lo && r <= hi {
                            for (c, _) in cells {
                                out.insert((sid, CellAddr { row: r, col: c }));
                            }
                        }
                    }
                }
            }
        }
        Expr::NamedRef(nm) => {
            if let Some((dsid, rect)) = wb.resolve_defined_name_in_sheet(host_sheet, nm) {
                for r in rect.min_row..=rect.max_row {
                    for c in rect.min_col..=rect.max_col {
                        out.insert((dsid, CellAddr { row: r, col: c }));
                    }
                }
            } else if let Some(def_f) = wb.resolve_defined_formula_in_sheet(host_sheet, nm) {
                let f_eq = if def_f.starts_with('=') {
                    def_f.to_owned()
                } else {
                    format!("={}", def_f)
                };
                if let Ok(sub_ast) = parse_formula(&f_eq) {
                    collect_direct_expr_refs(&sub_ast, host_sheet, wb, out);
                }
            }
        }
        Expr::TableRef { table, .. } => {
            if let Some(tbl) =
                wb.resolve_table(host_sheet, CellAddr { row: 1, col: 1 }, table.as_deref())
            {
                for r in tbl.rect.min_row..=tbl.rect.max_row {
                    for c in tbl.rect.min_col..=tbl.rect.max_col {
                        out.insert((tbl.sheet_id, CellAddr { row: r, col: c }));
                    }
                }
            }
        }
        Expr::ArrayLit(rows) => {
            for r in rows {
                for e in r {
                    collect_direct_expr_refs(e, host_sheet, wb, out);
                }
            }
        }
        Expr::RefUnion(items) | Expr::Call(_, items) => {
            for e in items {
                collect_direct_expr_refs(e, host_sheet, wb, out);
            }
        }
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) | Expr::Binary(_, a, b) => {
            collect_direct_expr_refs(a, host_sheet, wb, out);
            collect_direct_expr_refs(b, host_sheet, wb, out);
        }
        Expr::Paren(inner)
        | Expr::ImplicitIntersect(inner)
        | Expr::UnaryNeg(inner)
        | Expr::UnaryPlus(inner)
        | Expr::Percent(inner) => {
            collect_direct_expr_refs(inner, host_sheet, wb, out);
        }
        Expr::Invoke(callee, args) => {
            collect_direct_expr_refs(callee, host_sheet, wb, out);
            for a in args {
                collect_direct_expr_refs(a, host_sheet, wb, out);
            }
        }
        Expr::Omitted | Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::ErrorLit(_) => {}
    }
}

fn expr_contains_volatile_call(expr: &Expr) -> bool {
    match expr {
        Expr::Call(name, args) => {
            let up = name.trim_start_matches("_xlfn.").to_ascii_uppercase();
            if matches!(
                up.as_str(),
                "NOW" | "TODAY" | "RAND" | "RANDBETWEEN" | "RANDARRAY" | "OFFSET" | "INDIRECT"
            ) {
                return true;
            }
            args.iter().any(expr_contains_volatile_call)
        }
        Expr::ArrayLit(rows) => rows
            .iter()
            .any(|r| r.iter().any(expr_contains_volatile_call)),
        Expr::RefUnion(items) => items.iter().any(expr_contains_volatile_call),
        Expr::RefIntersect(a, b) | Expr::DynamicRange(a, b) | Expr::Binary(_, a, b) => {
            expr_contains_volatile_call(a) || expr_contains_volatile_call(b)
        }
        Expr::Paren(e)
        | Expr::ImplicitIntersect(e)
        | Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e) => expr_contains_volatile_call(e),
        Expr::Invoke(callee, args) => {
            expr_contains_volatile_call(callee) || args.iter().any(expr_contains_volatile_call)
        }
        _ => false,
    }
}

fn normalize_formula_column_skeleton(expr: &Expr, row: u32) -> String {
    match expr {
        Expr::Cell(q, a) => {
            let dr = (a.addr.row as i64) - (row as i64);
            let r_tok = if a.lock_row {
                format!("${}", a.addr.row)
            } else {
                format!("R[{}]", dr)
            };
            format!(
                "{:?}:C{}{}:{}",
                q,
                if a.lock_col { "$" } else { "" },
                a.addr.col,
                r_tok
            )
        }
        Expr::Range(q, a1, a2) => format!(
            "RNG({}, {})",
            normalize_formula_column_skeleton(&Expr::Cell(q.clone(), *a1), row),
            normalize_formula_column_skeleton(&Expr::Cell(q.clone(), *a2), row),
        ),
        Expr::Binary(op, l, r) => format!(
            "({:?} {} {})",
            op,
            normalize_formula_column_skeleton(l, row),
            normalize_formula_column_skeleton(r, row)
        ),
        Expr::Call(nm, args) => {
            let parts: Vec<String> = args
                .iter()
                .map(|a| normalize_formula_column_skeleton(a, row))
                .collect();
            format!("{}({})", nm.to_ascii_uppercase(), parts.join(","))
        }
        Expr::Paren(e) => normalize_formula_column_skeleton(e, row),
        Expr::ImplicitIntersect(e) => format!("@ {}", normalize_formula_column_skeleton(e, row)),
        Expr::UnaryNeg(e) => format!("-{}", normalize_formula_column_skeleton(e, row)),
        Expr::UnaryPlus(e) => format!("+{}", normalize_formula_column_skeleton(e, row)),
        Expr::Percent(e) => format!("{}%", normalize_formula_column_skeleton(e, row)),
        Expr::Number(n) => format!("N({})", n),
        Expr::Text(s) => format!("S({})", s),
        Expr::Bool(b) => format!("B({})", b),
        other => format!("{:?}", other),
    }
}

impl WorkbookEngine {
    /// Enables protection on `sheet` using `spec` and an optional password.
    pub fn protect_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        mut spec: SheetProtectionSpec,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        spec.enabled = true;
        if let Some(pw) = password {
            if !pw.is_empty() {
                spec.legacy_password_hash = Some(ecma376_legacy_password_hash(pw));
                let salt = b"xlsx6-ecma376-agile-salt".to_vec();
                let spin = if spec.agile_sha256_spin_count == 0 {
                    1_000
                } else {
                    spec.agile_sha256_spin_count.min(10_000)
                };
                spec.agile_sha256_spin_count = spin;
                spec.agile_sha256_digest =
                    Some(ecma376_agile_sha256_password_digest(pw, &salt, spin));
                spec.agile_sha256_salt = Some(salt);
            }
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.sheet_protections.insert(sid, spec);
            Ok(())
        })
    }

    /// Disables protection on `sheet` after verifying the optional password.
    pub fn unprotect_sheet(
        &mut self,
        sheet: impl IntoSheetSelector,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        if let Some(spec) = self.editor_meta.sheet_protections.get(&sid) {
            if spec.enabled {
                if let (Some(salt), Some(expected_digest)) =
                    (&spec.agile_sha256_salt, &spec.agile_sha256_digest)
                {
                    let pw = password.unwrap_or("");
                    let actual = ecma376_agile_sha256_password_digest(
                        pw,
                        salt,
                        spec.agile_sha256_spin_count,
                    );
                    if &actual != expected_digest {
                        return Err(EngineError::SheetProtected(
                            "incorrect worksheet protection password".to_owned(),
                        ));
                    }
                } else if let Some(expected_xor) = spec.legacy_password_hash {
                    let pw = password.unwrap_or("");
                    if ecma376_legacy_password_hash(pw) != expected_xor {
                        return Err(EngineError::SheetProtected(
                            "incorrect worksheet protection password".to_owned(),
                        ));
                    }
                }
            }
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.sheet_protections.remove(&sid);
            Ok(())
        })
    }

    /// Returns `true` if `sheet` currently has sheet protection enabled.
    pub fn is_sheet_protected(&self, sheet: impl IntoSheetSelector) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self
            .editor_meta
            .sheet_protections
            .get(&sid)
            .is_some_and(|sp| sp.enabled))
    }

    /// Returns the `SheetProtectionSpec` configured on `sheet`, if any.
    pub fn sheet_protection(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<Option<&SheetProtectionSpec>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self.editor_meta.sheet_protections.get(&sid))
    }

    /// Sets cell-level `CellProtectionFlags` (locked and formula-hidden) across `rect`.
    pub fn set_range_protection_flags(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        flags: CellProtectionFlags,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            for r in rect.min_row..=rect.max_row {
                for c in rect.min_col..=rect.max_col {
                    let addr = CellAddr { row: r, col: c };
                    if flags == CellProtectionFlags::default() {
                        eng.editor_meta.cell_protection_flags.remove(&(sid, addr));
                    } else {
                        eng.editor_meta
                            .cell_protection_flags
                            .insert((sid, addr), flags);
                    }
                }
            }
            Ok(())
        })
    }

    /// Returns the effective `CellProtectionFlags` for `(sheet, coord)`.
    pub fn cell_protection_flags(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<CellProtectionFlags, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        Ok(self
            .editor_meta
            .cell_protection_flags
            .get(&(sid, addr))
            .copied()
            .unwrap_or_default())
    }

    /// Checks whether writing to `(sid, addr)` is permitted under active sheet protection.
    pub fn verify_sheet_cell_write_allowed(
        &self,
        sid: SheetId,
        addr: CellAddr,
    ) -> Result<(), EngineError> {
        if let Some(spec) = self.editor_meta.sheet_protections.get(&sid) {
            if spec.enabled {
                let flags = self
                    .editor_meta
                    .cell_protection_flags
                    .get(&(sid, addr))
                    .copied()
                    .unwrap_or_default();
                if !flags.locked {
                    return Ok(());
                }
                if spec
                    .allow_edit_ranges
                    .iter()
                    .any(|ar| ar.password_hash_xor16.is_none() && ar.rect.contains(addr))
                {
                    return Ok(());
                }
                let sh_name = self
                    .sheets
                    .get(sid.0 as usize)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("SheetId({})", sid.0));
                return Err(EngineError::SheetProtected(sh_name));
            }
        }
        Ok(())
    }

    /// Protects workbook structure and/or window layout with an optional legacy password hash.
    pub fn protect_workbook_structure(
        &mut self,
        lock_structure: bool,
        lock_windows: bool,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        let hash = password
            .filter(|p| !p.is_empty())
            .map(ecma376_legacy_password_hash);
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.workbook_protection = WorkbookProtectionSpec {
                lock_structure,
                lock_windows,
                legacy_password_hash: hash,
            };
            Ok(())
        })
    }

    /// Unprotects workbook structure and window layout after verifying the optional password.
    pub fn unprotect_workbook_structure(
        &mut self,
        password: Option<&str>,
    ) -> Result<(), EngineError> {
        if let Some(expected) = self.editor_meta.workbook_protection.legacy_password_hash {
            let pw = password.unwrap_or("");
            if ecma376_legacy_password_hash(pw) != expected {
                return Err(EngineError::WorkbookProtected(
                    "incorrect workbook structure password".to_owned(),
                ));
            }
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.workbook_protection = WorkbookProtectionSpec::default();
            Ok(())
        })
    }

    /// Returns `true` if workbook sheet-structure protection is currently enabled.
    pub fn is_workbook_structure_protected(&self) -> bool {
        self.editor_meta.workbook_protection.lock_structure
    }

    /// Returns all cells directly referenced by the formula in `(sheet, coord)`.
    pub fn trace_direct_precedents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let raw_opt = self.sheets[sid.0 as usize]
            .get(addr)
            .and_then(|sc| sc.raw_formula.as_deref());
        let raw_f = match raw_opt {
            Some(f) => f,
            None => return Ok(Vec::new()),
        };
        let ast = match parse_formula(raw_f) {
            Ok(a) => a,
            Err(_) => return Ok(Vec::new()),
        };
        let mut set = BTreeSet::new();
        collect_direct_expr_refs(&ast, sid, self, &mut set);
        set.remove(&(sid, addr));
        Ok(set
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    /// Returns the transitive closure of all precedent cells feeding `(sheet, coord)`.
    pub fn trace_all_precedents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back((sid, addr));

        while let Some((cur_s, cur_a)) = queue.pop_front() {
            if let Ok(direct) = self.trace_direct_precedents(cur_s, cur_a) {
                for node in direct {
                    if (node.sheet, node.addr) != (sid, addr)
                        && visited.insert((node.sheet, node.addr))
                    {
                        queue.push_back((node.sheet, node.addr));
                    }
                }
            }
        }

        Ok(visited
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    fn build_full_dependency_adjacency(&self) -> (CellAdjacencyMap, CellAdjacencyMap) {
        let mut precedents_map: BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>> =
            BTreeMap::new();
        let mut dependents_map: BTreeMap<(SheetId, CellAddr), Vec<(SheetId, CellAddr)>> =
            BTreeMap::new();

        for s_idx in 0..self.sheets.len() {
            let sid = SheetId(s_idx as u16);
            for (r, cells) in self.sheets[s_idx].iter_all_rows() {
                for (c, sc) in cells {
                    if let Some(ref rf) = sc.raw_formula {
                        if let Ok(ast) = parse_formula(rf) {
                            let host = (sid, CellAddr { row: r, col: c });
                            let mut set = BTreeSet::new();
                            collect_direct_expr_refs(&ast, sid, self, &mut set);
                            let list: Vec<(SheetId, CellAddr)> = set.into_iter().collect();
                            for &prec in &list {
                                dependents_map.entry(prec).or_default().push(host);
                            }
                            precedents_map.insert(host, list);
                        }
                    }
                }
            }
        }
        (precedents_map, dependents_map)
    }

    /// Returns all formula cells that directly reference `(sheet, coord)`.
    pub fn trace_direct_dependents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let (_, dep_map) = self.build_full_dependency_adjacency();
        let mut list = dep_map.get(&(sid, addr)).cloned().unwrap_or_default();
        list.retain(|&x| x != (sid, addr));
        list.sort();
        list.dedup();
        Ok(list
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    /// Returns the transitive closure of all formula cells depending on `(sheet, coord)`.
    pub fn trace_all_dependents(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Vec<AuditCellRef>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let (_, dep_map) = self.build_full_dependency_adjacency();

        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back((sid, addr));
        while let Some(cur) = queue.pop_front() {
            if let Some(children) = dep_map.get(&cur) {
                for &ch in children {
                    if ch != (sid, addr) && visited.insert(ch) {
                        queue.push_back(ch);
                    }
                }
            }
        }

        Ok(visited
            .into_iter()
            .map(|(s, a)| AuditCellRef {
                sheet: s,
                sheet_name: self.sheets[s.0 as usize].name.clone(),
                addr: a,
            })
            .collect())
    }

    /// Detects and returns all strongly connected circular reference cycles across the workbook.
    pub fn detect_circular_reference_cycles(&self) -> Vec<Vec<AuditCellRef>> {
        let (prec_map, _) = self.build_full_dependency_adjacency();
        let nodes: Vec<(SheetId, CellAddr)> = prec_map.keys().copied().collect();
        let node_idx_map: HashMap<(SheetId, CellAddr), usize> = nodes
            .iter()
            .copied()
            .enumerate()
            .map(|(i, n)| (n, i))
            .collect();

        let n_count = nodes.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_count];
        let mut self_loop = vec![false; n_count];
        for (u_idx, &u_coord) in nodes.iter().enumerate() {
            if let Some(precs) = prec_map.get(&u_coord) {
                for &v_coord in precs {
                    if v_coord == u_coord {
                        self_loop[u_idx] = true;
                    }
                    if let Some(&v_idx) = node_idx_map.get(&v_coord) {
                        adj[u_idx].push(v_idx);
                    }
                }
            }
        }

        let mut index_counter = 0usize;
        let mut indices: Vec<Option<usize>> = vec![None; n_count];
        let mut lowlink: Vec<usize> = vec![0; n_count];
        let mut on_stack = vec![false; n_count];
        let mut tarjan_stack: Vec<usize> = Vec::new();
        let mut cycles: Vec<Vec<AuditCellRef>> = Vec::new();

        for start in 0..n_count {
            if indices[start].is_some() {
                continue;
            }
            let mut dfs_frames: Vec<(usize, usize)> = vec![(start, 0)];
            indices[start] = Some(index_counter);
            lowlink[start] = index_counter;
            index_counter += 1;
            tarjan_stack.push(start);
            on_stack[start] = true;

            while let Some((v, edge_pos)) = dfs_frames.last_mut() {
                let v_copy = *v;
                if *edge_pos < adj[v_copy].len() {
                    let w = adj[v_copy][*edge_pos];
                    *edge_pos += 1;
                    if indices[w].is_none() {
                        indices[w] = Some(index_counter);
                        lowlink[w] = index_counter;
                        index_counter += 1;
                        tarjan_stack.push(w);
                        on_stack[w] = true;
                        dfs_frames.push((w, 0));
                    } else if on_stack[w] {
                        if let Some(w_idx) = indices[w] {
                            if w_idx < lowlink[v_copy] {
                                lowlink[v_copy] = w_idx;
                            }
                        }
                    }
                } else {
                    dfs_frames.pop();
                    if let Some(&(parent, _)) = dfs_frames.last() {
                        if lowlink[v_copy] < lowlink[parent] {
                            lowlink[parent] = lowlink[v_copy];
                        }
                    }
                    if Some(lowlink[v_copy]) == indices[v_copy] {
                        let mut scc = Vec::new();
                        while let Some(w) = tarjan_stack.pop() {
                            on_stack[w] = false;
                            scc.push(w);
                            if w == v_copy {
                                break;
                            }
                        }
                        if scc.len() > 1 || (scc.len() == 1 && self_loop[scc[0]]) {
                            scc.reverse();
                            let mut comp: Vec<AuditCellRef> = scc
                                .into_iter()
                                .map(|idx| {
                                    let (s, a) = nodes[idx];
                                    AuditCellRef {
                                        sheet: s,
                                        sheet_name: self.sheets[s.0 as usize].name.clone(),
                                        addr: a,
                                    }
                                })
                                .collect();
                            comp.sort();
                            cycles.push(comp);
                        }
                    }
                }
            }
        }
        cycles.sort();
        cycles
    }

    /// Evaluates the formula at `(sheet, coord)` into a hierarchical step-by-step evaluation tree.
    pub fn evaluate_formula_step_tree(
        &self,
        sheet: impl IntoSheetSelector,
        coord: impl IntoCellCoord,
    ) -> Result<Option<FormulaStepEvalNode>, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let addr = coord.resolve_addr()?;
        let raw_f = match self.sheets[sid.0 as usize]
            .get(addr)
            .and_then(|sc| sc.raw_formula.as_deref())
        {
            Some(f) => f,
            None => return Ok(None),
        };
        let ast = parse_formula(raw_f).map_err(|e| {
            EngineError::InvalidActionPayload(format!(
                "cannot step-evaluate unparseable formula '{}': {}",
                raw_f,
                e.as_excel_str()
            ))
        })?;

        let mut plan = QueryPlanContext::default();
        let node = self.eval_expr_step_recursive(&ast, sid, addr, &mut plan);
        Ok(Some(node))
    }

    fn eval_expr_step_recursive(
        &self,
        expr: &Expr,
        sid: SheetId,
        caller: CellAddr,
        plan: &mut QueryPlanContext,
    ) -> FormulaStepEvalNode {
        let children: Vec<FormulaStepEvalNode> = match expr {
            Expr::Paren(inner)
            | Expr::ImplicitIntersect(inner)
            | Expr::UnaryNeg(inner)
            | Expr::UnaryPlus(inner)
            | Expr::Percent(inner) => vec![self.eval_expr_step_recursive(inner, sid, caller, plan)],
            Expr::Binary(_, l, r) | Expr::RefIntersect(l, r) | Expr::DynamicRange(l, r) => vec![
                self.eval_expr_step_recursive(l, sid, caller, plan),
                self.eval_expr_step_recursive(r, sid, caller, plan),
            ],
            Expr::Call(_, args) => args
                .iter()
                .map(|a| self.eval_expr_step_recursive(a, sid, caller, plan))
                .collect(),
            Expr::Invoke(callee, args) => {
                let mut v = vec![self.eval_expr_step_recursive(callee, sid, caller, plan)];
                for a in args {
                    v.push(self.eval_expr_step_recursive(a, sid, caller, plan));
                }
                v
            }
            _ => Vec::new(),
        };

        let out =
            evaluate_cell_with_mode(expr, sid, caller, self, plan, FormulaEvalMode::DynamicArray);
        let scalar = match out {
            EvalOutput::Scalar(v) => v,
            EvalOutput::Array(grid) => grid.get(0, 0).clone(),
        };
        let s = stringify_formula_a1(expr);
        let clean_s = s.strip_prefix('=').unwrap_or(&s).to_owned();
        FormulaStepEvalNode {
            expr_a1: clean_s,
            evaluated: scalar,
            children,
        }
    }

    /// Audits the entire workbook for formula errors, circular cycles, and consistency issues.
    pub fn audit_workbook_health(&self) -> WorkbookHealthReport {
        let mut total_populated = 0usize;
        let mut total_formulas = 0usize;
        let mut total_errors = 0usize;
        let mut issues = Vec::new();

        let (_, dep_map) = self.build_full_dependency_adjacency();
        let cycles = self.detect_circular_reference_cycles();
        for cyc in &cycles {
            if let Some(first) = cyc.first() {
                issues.push(WorkbookAuditIssue {
                    sheet: Some(first.sheet),
                    addr: Some(first.addr),
                    kind: WorkbookAuditIssueKind::CircularReference,
                    summary: format!(
                        "circular dependency loop spanning {} formula cell(s)",
                        cyc.len()
                    ),
                });
            }
        }

        for s_idx in 0..self.sheets.len() {
            let sid = SheetId(s_idx as u16);
            let mut col_skeletons: HashMap<u16, Vec<(u32, String)>> = HashMap::new();

            for (r, cells) in self.sheets[s_idx].iter_all_rows() {
                for (c, sc) in cells {
                    if sc.is_spill_ghost {
                        continue;
                    }
                    let addr = CellAddr { row: r, col: c };
                    if !sc.value.is_blank() || sc.raw_formula.is_some() {
                        total_populated += 1;
                    }

                    if let CellValue::Error(err) = sc.value {
                        total_errors += 1;
                        let kind = if err == CalcError::Spill {
                            WorkbookAuditIssueKind::SpillBlocked
                        } else {
                            WorkbookAuditIssueKind::ErrorCell(err)
                        };
                        issues.push(WorkbookAuditIssue {
                            sheet: Some(sid),
                            addr: Some(addr),
                            kind,
                            summary: format!(
                                "{}!{} evaluated to {}",
                                self.sheets[s_idx].name,
                                addr.to_a1(),
                                err.as_excel_str()
                            ),
                        });
                    }

                    if sc.raw_formula.is_none() {
                        if let CellValue::Text(ref txt) = sc.value {
                            let trimmed = txt.trim();
                            if !trimmed.is_empty()
                                && !trimmed.starts_with('0')
                                && trimmed.parse::<f64>().is_ok()
                            {
                                issues.push(WorkbookAuditIssue {
                                    sheet: Some(sid),
                                    addr: Some(addr),
                                    kind: WorkbookAuditIssueKind::NumberStoredAsText,
                                    summary: format!(
                                        "numeric literal '{}' stored as text string",
                                        trimmed
                                    ),
                                });
                            }
                        }
                    }

                    if let Some(ref rf) = sc.raw_formula {
                        total_formulas += 1;
                        if let Ok(ast) = parse_formula(rf) {
                            if expr_contains_volatile_call(&ast) {
                                issues.push(WorkbookAuditIssue {
                                    sheet: Some(sid),
                                    addr: Some(addr),
                                    kind: WorkbookAuditIssueKind::VolatileFormulaHotspot,
                                    summary: format!("volatile formula '{}' forces recalc", rf),
                                });
                            }
                            let skel = normalize_formula_column_skeleton(&ast, r);
                            col_skeletons.entry(c).or_default().push((r, skel));
                        }
                        if !dep_map.contains_key(&(sid, addr)) {
                            let _ = WorkbookAuditIssueKind::UnreferencedFormulaOutput;
                        }
                    }
                }
            }

            for (col, mut entries) in col_skeletons {
                entries.sort_by_key(|e| e.0);
                if entries.len() >= 4 {
                    let mut counts: HashMap<&str, usize> = HashMap::new();
                    for (_, sk) in &entries {
                        *counts.entry(sk.as_str()).or_insert(0) += 1;
                    }
                    if let Some((&dominant, &dom_cnt)) = counts.iter().max_by_key(|kv| kv.1) {
                        if dom_cnt >= 3 && dom_cnt < entries.len() {
                            for (row, sk) in &entries {
                                if sk != dominant {
                                    issues.push(WorkbookAuditIssue {
                                        sheet: Some(sid),
                                        addr: Some(CellAddr { row: *row, col }),
                                        kind: WorkbookAuditIssueKind::InconsistentColumnFormula,
                                        summary: "formula differs from neighboring rows in column"
                                            .to_owned(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        for rec in &self.defined_name_records {
            let trimmed = rec.formula.trim();
            let f_eq = if trimmed.starts_with('=') {
                trimmed.to_owned()
            } else {
                format!("={}", trimmed)
            };
            if trimmed.is_empty() || trimmed.contains("#REF!") || parse_formula(&f_eq).is_err() {
                issues.push(WorkbookAuditIssue {
                    sheet: rec.local_sheet_id.map(SheetId),
                    addr: None,
                    kind: WorkbookAuditIssueKind::EmptyOrInvalidDefinedName(rec.name.clone()),
                    summary: format!(
                        "defined name '{}' has broken formula '{}'",
                        rec.name, rec.formula
                    ),
                });
            }
        }

        WorkbookHealthReport {
            total_sheets: self.sheets.len(),
            total_populated_cells: total_populated,
            total_formula_cells: total_formulas,
            total_error_cells: total_errors,
            circular_cycles: cycles,
            issues,
        }
    }
}
