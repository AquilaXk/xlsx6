//! Cost-Based Spreadsheet Query Optimizer (`CalcQueryOptimizer`) with explicit CPU/memory
//! trade-off modeling, full-column `A:A` extent pruning, Zone-Map predicate pushdown,
//! amortized Robin-Hood lookup index selection, spilled-array CSE sharing, topological
//! dependency wave batching, and `explain_calc_plan()` introspection.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use xlsx6_grid::{col_to_letters, CellAddr, PackedCoord, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

use crate::ast::{fingerprint_pure_expr, Expr, SheetQual};
use crate::bytecode::compile_expr_to_bytecode;
use crate::dag::DepGraph;
use crate::optimizer::WorkbookView;

/// Hardware and memory trade-off cost weights governing physical operator selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostModel {
    /// Estimated nanosecond cost to inspect 1 cell in a sequential sparse range scan.
    pub seq_scan_per_cell_ns: f64,
    /// Estimated nanosecond cost per 64-row Zone-Map stripe probe.
    pub zone_stripe_probe_ns: f64,
    /// Estimated nanosecond cost per 4,096-row Super-Stripe probe.
    pub super_stripe_probe_ns: f64,
    /// Estimated nanosecond cost per row to build a `RobinHoodLookupIndex`.
    pub robin_hood_build_per_row_ns: f64,
    /// Estimated nanosecond cost per O(1) `RobinHoodLookupIndex` probe.
    pub robin_hood_probe_ns: f64,
    /// Estimated nanosecond cost per O(log N) binary-search approximate lookup step.
    pub binary_search_step_ns: f64,
    /// Estimated nanosecond cost to probe the FNV-1a AST CSE cache.
    pub cse_lookup_ns: f64,
    /// Estimated bytes per entry consumed by a `RobinHoodLookupIndex`.
    pub bytes_per_index_entry: usize,
    /// Maximum total memory budget allowed for all materialized lookup indexes combined.
    pub memory_budget_bytes: usize,
    /// Minimum amortized probe count before building a lookup index is considered worthwhile.
    pub min_amortized_probes: usize,
    /// Relative speed advantage required (`seq_cost > index_cost * speedup_threshold`) to build an index.
    pub index_speedup_threshold: f64,
    /// Nanosecond cost multiplier for bytecode VM vs recursive AST tree-walk.
    pub bytecode_speedup_factor: f64,
}

impl Default for CostModel {
    fn default() -> Self {
        Self {
            seq_scan_per_cell_ns: 14.0,
            zone_stripe_probe_ns: 6.5,
            super_stripe_probe_ns: 8.0,
            robin_hood_build_per_row_ns: 32.0,
            robin_hood_probe_ns: 18.0,
            binary_search_step_ns: 9.0,
            cse_lookup_ns: 12.0,
            bytes_per_index_entry: 56,
            memory_budget_bytes: 32 * 1024 * 1024, // 32 MiB default index budget
            min_amortized_probes: 3,
            index_speedup_threshold: 1.25,
            bytecode_speedup_factor: 2.6,
        }
    }
}

impl CostModel {
    /// Preset favoring ultra-low memory footprint (e.g., WASM / constrained containers).
    pub fn memory_constrained(budget_bytes: usize) -> Self {
        Self {
            memory_budget_bytes: budget_bytes,
            min_amortized_probes: 8,
            index_speedup_threshold: 2.0,
            ..Self::default()
        }
    }

    /// Preset favoring aggressive query throughput for large financial/analytical models.
    pub fn throughput_first() -> Self {
        Self {
            memory_budget_bytes: 256 * 1024 * 1024,
            min_amortized_probes: 2,
            index_speedup_threshold: 1.05,
            ..Self::default()
        }
    }
}

/// Physical execution operator chosen by the Cost-Based Query Optimizer.
#[derive(Debug, Clone, PartialEq)]
pub enum PhysicalOperator {
    /// Full-column (`A:A`) or full-row (`1:1`) reference clipped to populated sheet extent.
    ExtentPrunedScan {
        logical_rows: u32,
        pruned_rows: u32,
        cells_eliminated: u64,
    },
    /// 64-row `ColZoneMap` stripe fast-fold / min-max predicate pushdown.
    ZoneMapPushdown {
        stripes: u32,
        super_stripes: u32,
        predicate_pushed: bool,
    },
    /// O(1) open-addressed `RobinHoodLookupIndex` probe (amortized across repeated queries).
    RobinHoodIndexProbe {
        range_rows: u32,
        amortized_probes: usize,
        est_memory_bytes: usize,
    },
    /// Sequential bitset scan chosen over index build due to low probe count or memory budget.
    BitsetSequentialScan {
        range_rows: u32,
        reason: IndexSkipReason,
    },
    /// Shared FNV-1a AST Common Subexpression Elimination across spilled/repeated formulas.
    CseSharedNode {
        fingerprint: u64,
        shared_consumers: usize,
    },
    /// Compiled 64-bit packed bytecode VM execution (zero AST tree-walk).
    BytecodeVmEval {
        op_count: usize,
        constant_folds: u32,
    },
    /// Full dynamic-array / HOF AST evaluator fallback.
    DynamicAstEval { volatile: bool },
}

/// Explicit trade-off rationale when an index build is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexSkipReason {
    BelowMinAmortizedProbes,
    BuildCostExceedsScanSavings,
    MemoryBudgetExceeded,
    RangeTooSmall,
}

impl IndexSkipReason {
    pub fn as_str(self) -> &'static str {
        match self {
            IndexSkipReason::BelowMinAmortizedProbes => "below_min_amortized_probes",
            IndexSkipReason::BuildCostExceedsScanSavings => "build_cost_exceeds_scan_savings",
            IndexSkipReason::MemoryBudgetExceeded => "memory_budget_exceeded",
            IndexSkipReason::RangeTooSmall => "range_too_small",
        }
    }
}

/// Per-range lookup index trade-off decision recorded in the execution plan.
#[derive(Debug, Clone, PartialEq)]
pub struct LookupIndexPlan {
    pub sheet: SheetId,
    pub col: u16,
    pub min_row: u32,
    pub max_row: u32,
    pub populated_rows: u32,
    pub probe_count: usize,
    pub materialize_index: bool,
    pub skip_reason: Option<IndexSkipReason>,
    pub est_seq_cost_ns: f64,
    pub est_indexed_cost_ns: f64,
    pub est_memory_bytes: usize,
}

/// Summary of a Common Subexpression Elimination (CSE) cluster across formulas.
#[derive(Debug, Clone, PartialEq)]
pub struct CseClusterPlan {
    pub fingerprint: u64,
    pub consumer_count: usize,
    pub est_saved_ns: f64,
    pub sample_coord: PackedCoord,
}

/// Per-formula planned physical execution node.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaPlanNode {
    pub coord: PackedCoord,
    pub operators: Vec<PhysicalOperator>,
    pub est_naive_cost_ns: f64,
    pub est_optimized_cost_ns: f64,
    pub topo_wave: u32,
    pub is_volatile: bool,
}

/// Complete explainable physical execution plan for a workbook calculation epoch.
#[derive(Debug, Clone)]
pub struct CalcExecutionPlan {
    pub cost_model: CostModel,
    pub total_formulas: usize,
    pub volatile_formulas: usize,
    pub bytecode_eligible_formulas: usize,
    pub extent_pruned_refs: usize,
    pub total_cells_pruned: u64,
    pub zone_map_pushdowns: usize,
    pub index_decisions: Vec<LookupIndexPlan>,
    pub total_index_memory_bytes: usize,
    pub cse_clusters: Vec<CseClusterPlan>,
    pub topo_wave_count: u32,
    pub est_total_naive_ns: f64,
    pub est_total_optimized_ns: f64,
    pub nodes: Vec<FormulaPlanNode>,
}

impl CalcExecutionPlan {
    /// Expected speedup ratio (`est_total_naive_ns / est_total_optimized_ns`).
    pub fn estimated_speedup(&self) -> f64 {
        if self.est_total_optimized_ns <= 1e-9 {
            1.0
        } else {
            (self.est_total_naive_ns / self.est_total_optimized_ns).max(1.0)
        }
    }

    /// Formats a clean human-readable `EXPLAIN` execution plan report (inspired by SQL EXPLAIN ANALYZE).
    pub fn explain_text(&self) -> String {
        let mut out = String::with_capacity(1024);
        let _ = writeln!(out, "=== xlsx6 Cost-Based Calculation Plan (EXPLAIN) ===");
        let _ = writeln!(
            out,
            "Formulas: {} total ({} bytecode-VM, {} volatile) | Topo Waves: {}",
            self.total_formulas,
            self.bytecode_eligible_formulas,
            self.volatile_formulas,
            self.topo_wave_count
        );
        let _ = writeln!(
            out,
            "Cost Model: seq={:.1}ns/cell, zone={:.1}ns/stripe, rh_build={:.1}ns/row, rh_probe={:.1}ns, mem_budget={} KiB",
            self.cost_model.seq_scan_per_cell_ns,
            self.cost_model.zone_stripe_probe_ns,
            self.cost_model.robin_hood_build_per_row_ns,
            self.cost_model.robin_hood_probe_ns,
            self.cost_model.memory_budget_bytes / 1024
        );
        let _ = writeln!(
            out,
            "Estimated Cost: naive={:.1} us -> optimized={:.1} us (est. {:.2}x speedup)",
            self.est_total_naive_ns / 1_000.0,
            self.est_total_optimized_ns / 1_000.0,
            self.estimated_speedup()
        );
        let _ = writeln!(
            out,
            "Optimizations: extent_pruned_refs={} ({} cells eliminated), zone_map_pushdowns={}, cse_clusters={}, index_mem={} B",
            self.extent_pruned_refs,
            self.total_cells_pruned,
            self.zone_map_pushdowns,
            self.cse_clusters.len(),
            self.total_index_memory_bytes
        );

        if !self.index_decisions.is_empty() {
            let _ = writeln!(out, "\n-- Lookup Index Trade-Off Decisions --");
            for d in &self.index_decisions {
                let decision = if d.materialize_index {
                    "BUILD RobinHoodIndex".to_owned()
                } else {
                    format!(
                        "SKIP ({})",
                        d.skip_reason.map(|r| r.as_str()).unwrap_or("unknown")
                    )
                };
                let _ = writeln!(
                    out,
                    "  Sheet#{}!{col}{r1}:{col}{r2} (rows={rows}, probes={probes}): {dec} | seq={seq:.1}us vs idx={idx:.1}us | mem={mem}B",
                    d.sheet.0,
                    col = col_to_letters(d.col),
                    r1 = d.min_row,
                    r2 = d.max_row,
                    rows = d.populated_rows,
                    probes = d.probe_count,
                    dec = decision,
                    seq = d.est_seq_cost_ns / 1_000.0,
                    idx = d.est_indexed_cost_ns / 1_000.0,
                    mem = d.est_memory_bytes,
                );
            }
        }

        if !self.cse_clusters.is_empty() {
            let _ = writeln!(out, "\n-- Shared CSE Subexpression Clusters --");
            for c in self.cse_clusters.iter().take(12) {
                let _ = writeln!(
                    out,
                    "  CSE#{:016x}: consumers={} | est_saved={:.1}us | anchor=Sheet#{}!{}",
                    c.fingerprint,
                    c.consumer_count,
                    c.est_saved_ns / 1_000.0,
                    c.sample_coord.sheet().0,
                    c.sample_coord.addr().to_a1()
                );
            }
        }

        if !self.nodes.is_empty() {
            let _ = writeln!(
                out,
                "\n-- Sample Physical Formula Plans (top 15 by naive cost) --"
            );
            let mut sorted: Vec<&FormulaPlanNode> = self.nodes.iter().collect();
            sorted.sort_by(|a, b| b.est_naive_cost_ns.total_cmp(&a.est_naive_cost_ns));
            for n in sorted.into_iter().take(15) {
                let _ = writeln!(
                    out,
                    "  [Wave {}] Sheet#{}!{}: {:.1}us -> {:.1}us | ops={:?}",
                    n.topo_wave,
                    n.coord.sheet().0,
                    n.coord.addr().to_a1(),
                    n.est_naive_cost_ns / 1_000.0,
                    n.est_optimized_cost_ns / 1_000.0,
                    n.operators
                );
            }
        }

        out
    }

    /// Serializes plan summary to deterministic JSON without external crates.
    pub fn explain_json(&self) -> String {
        let mut s = String::with_capacity(512);
        let _ = write!(
            s,
            "{{\"total_formulas\":{},\"volatile_formulas\":{},\"bytecode_eligible_formulas\":{},\"extent_pruned_refs\":{},\"total_cells_pruned\":{},\"zone_map_pushdowns\":{},\"cse_clusters\":{},\"topo_wave_count\":{},\"total_index_memory_bytes\":{},\"est_total_naive_ns\":{:.2},\"est_total_optimized_ns\":{:.2},\"estimated_speedup\":{:.3},\"index_decisions\":[",
            self.total_formulas,
            self.volatile_formulas,
            self.bytecode_eligible_formulas,
            self.extent_pruned_refs,
            self.total_cells_pruned,
            self.zone_map_pushdowns,
            self.cse_clusters.len(),
            self.topo_wave_count,
            self.total_index_memory_bytes,
            self.est_total_naive_ns,
            self.est_total_optimized_ns,
            self.estimated_speedup()
        );
        for (i, d) in self.index_decisions.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"sheet\":{},\"col\":{},\"min_row\":{},\"max_row\":{},\"populated_rows\":{},\"probe_count\":{},\"materialize_index\":{},\"est_seq_cost_ns\":{:.2},\"est_indexed_cost_ns\":{:.2},\"est_memory_bytes\":{}}}",
                d.sheet.0,
                d.col,
                d.min_row,
                d.max_row,
                d.populated_rows,
                d.probe_count,
                d.materialize_index,
                d.est_seq_cost_ns,
                d.est_indexed_cost_ns,
                d.est_memory_bytes
            );
        }
        s.push_str("]}");
        s
    }
}

/// Trade-off-aware Cost-Based Query Optimizer for workbook calculation plans.
#[derive(Debug, Clone)]
pub struct CalcQueryOptimizer {
    pub cost_model: CostModel,
}

impl Default for CalcQueryOptimizer {
    fn default() -> Self {
        Self::new(CostModel::default())
    }
}

impl CalcQueryOptimizer {
    pub fn new(cost_model: CostModel) -> Self {
        Self { cost_model }
    }

    /// Analyzes all formula ASTs in a workbook, computes optimal physical operators and trade-offs,
    /// and returns a full `CalcExecutionPlan`.
    pub fn build_plan(
        &self,
        view: &dyn WorkbookView,
        asts: &HashMap<PackedCoord, Expr>,
        dag: &DepGraph,
    ) -> CalcExecutionPlan {
        // 1. Gather lookup range probe frequencies and CSE subexpression counts across all ASTs
        let mut lookup_range_probes: BTreeMap<(SheetId, u16, u32, u32), usize> = BTreeMap::new();
        let mut cse_counts: HashMap<u64, (usize, PackedCoord, f64)> = HashMap::new();

        let mut coords: Vec<PackedCoord> = asts.keys().copied().collect();
        coords.sort_unstable();

        for &coord in &coords {
            if let Some(expr) = asts.get(&coord) {
                collect_lookup_ranges(expr, coord.sheet(), view, &mut lookup_range_probes);
                collect_cse_subexprs(expr, coord, view, &self.cost_model, &mut cse_counts);
            }
        }

        // 2. Make explicit CPU vs Memory trade-off decisions for each candidate lookup index
        let mut candidates: Vec<LookupIndexPlan> = Vec::new();
        for (&(sid, col, r1, r2), &probes) in &lookup_range_probes {
            let (pruned_r1, pruned_r2, populated_rows) = match view.sheet(sid) {
                Some(sh) => {
                    if let Some(ext) = sh.extent() {
                        let lo = r1.max(ext.min_row);
                        let hi = r2.min(ext.max_row);
                        if lo <= hi {
                            let pop = sh.iter_populated_in_rect(lo, col, hi, col).len() as u32;
                            (lo, hi, pop.max(1))
                        } else {
                            (r1, r1, 0)
                        }
                    } else {
                        (r1, r1, 0)
                    }
                }
                None => (r1, r2, 0),
            };
            let est_seq = (probes as f64)
                * (populated_rows as f64)
                * 0.5
                * self.cost_model.seq_scan_per_cell_ns;
            let build_cost = (populated_rows as f64) * self.cost_model.robin_hood_build_per_row_ns;
            let probe_cost = (probes as f64) * self.cost_model.robin_hood_probe_ns;
            let est_idx = build_cost + probe_cost;
            let est_mem = (populated_rows as usize).next_power_of_two().max(16)
                * self.cost_model.bytes_per_index_entry;

            let mut skip_reason = None;
            if populated_rows < 8 {
                skip_reason = Some(IndexSkipReason::RangeTooSmall);
            } else if probes < self.cost_model.min_amortized_probes {
                skip_reason = Some(IndexSkipReason::BelowMinAmortizedProbes);
            } else if est_seq <= est_idx * self.cost_model.index_speedup_threshold {
                skip_reason = Some(IndexSkipReason::BuildCostExceedsScanSavings);
            }

            candidates.push(LookupIndexPlan {
                sheet: sid,
                col,
                min_row: pruned_r1,
                max_row: pruned_r2,
                populated_rows,
                probe_count: probes,
                materialize_index: skip_reason.is_none(),
                skip_reason,
                est_seq_cost_ns: est_seq,
                est_indexed_cost_ns: est_idx,
                est_memory_bytes: est_mem,
            });
        }

        // Greedy knapsack by net savings per byte under `memory_budget_bytes`
        candidates.sort_by(|a, b| {
            let sa =
                (a.est_seq_cost_ns - a.est_indexed_cost_ns) / (a.est_memory_bytes.max(1) as f64);
            let sb =
                (b.est_seq_cost_ns - b.est_indexed_cost_ns) / (b.est_memory_bytes.max(1) as f64);
            sb.total_cmp(&sa)
        });
        let mut used_mem = 0usize;
        let mut materialized_set: HashMap<(SheetId, u16, u32, u32), LookupIndexPlan> =
            HashMap::new();
        for c in &mut candidates {
            if c.materialize_index {
                if used_mem + c.est_memory_bytes <= self.cost_model.memory_budget_bytes {
                    used_mem += c.est_memory_bytes;
                } else {
                    c.materialize_index = false;
                    c.skip_reason = Some(IndexSkipReason::MemoryBudgetExceeded);
                }
            }
            materialized_set.insert((c.sheet, c.col, c.min_row, c.max_row), c.clone());
        }

        // 3. Collect CSE clusters with >= 2 consumers
        let mut cse_clusters: Vec<CseClusterPlan> = cse_counts
            .iter()
            .filter_map(|(&fp, &(cnt, sample_coord, unit_cost))| {
                if cnt >= 2 {
                    let saved =
                        ((cnt - 1) as f64) * (unit_cost - self.cost_model.cse_lookup_ns).max(0.0);
                    Some(CseClusterPlan {
                        fingerprint: fp,
                        consumer_count: cnt,
                        est_saved_ns: saved,
                        sample_coord,
                    })
                } else {
                    None
                }
            })
            .collect();
        cse_clusters.sort_by(|a, b| b.est_saved_ns.total_cmp(&a.est_saved_ns));

        // 4. Compute topological wave levels via DepGraph schedule
        let schedule = dag.schedule_from(&coords);
        let mut wave_map: HashMap<PackedCoord, u32> = HashMap::new();
        for (i, &c) in schedule.ordered.iter().enumerate() {
            wave_map.insert(c.without_anchors(), (i / 64) as u32);
        }
        let topo_wave_count = wave_map.values().copied().max().map(|m| m + 1).unwrap_or(0);

        // 5. Build per-formula physical operator plan
        let mut nodes = Vec::with_capacity(coords.len());
        let mut volatile_formulas = 0usize;
        let mut bytecode_eligible_formulas = 0usize;
        let mut extent_pruned_refs = 0usize;
        let mut total_cells_pruned = 0u64;
        let mut zone_map_pushdowns = 0usize;
        let mut est_total_naive_ns = 0.0f64;
        let mut est_total_optimized_ns = 0.0f64;

        for &coord in &coords {
            let Some(expr) = asts.get(&coord) else {
                continue;
            };
            let is_vol = expr_is_volatile(expr);
            if is_vol {
                volatile_formulas += 1;
            }
            let mut ops = Vec::new();
            let mut naive_ns = 80.0f64;
            let mut opt_ns = 80.0f64;

            analyze_formula_ops(
                expr,
                coord.sheet(),
                view,
                &self.cost_model,
                &materialized_set,
                &cse_counts,
                &mut ops,
                &mut naive_ns,
                &mut opt_ns,
                &mut extent_pruned_refs,
                &mut total_cells_pruned,
                &mut zone_map_pushdowns,
            );

            if let Some(chunk) = compile_expr_to_bytecode(expr, coord.sheet(), view) {
                bytecode_eligible_formulas += 1;
                opt_ns = (opt_ns / self.cost_model.bytecode_speedup_factor).max(15.0);
                ops.push(PhysicalOperator::BytecodeVmEval {
                    op_count: chunk.ops.len(),
                    constant_folds: chunk.constant_folds,
                });
            } else {
                ops.push(PhysicalOperator::DynamicAstEval { volatile: is_vol });
            }

            est_total_naive_ns += naive_ns;
            est_total_optimized_ns += opt_ns;

            nodes.push(FormulaPlanNode {
                coord,
                operators: ops,
                est_naive_cost_ns: naive_ns,
                est_optimized_cost_ns: opt_ns,
                topo_wave: wave_map.get(&coord.without_anchors()).copied().unwrap_or(0),
                is_volatile: is_vol,
            });
        }

        CalcExecutionPlan {
            cost_model: self.cost_model,
            total_formulas: coords.len(),
            volatile_formulas,
            bytecode_eligible_formulas,
            extent_pruned_refs,
            total_cells_pruned,
            zone_map_pushdowns,
            index_decisions: candidates,
            total_index_memory_bytes: used_mem,
            cse_clusters,
            topo_wave_count,
            est_total_naive_ns,
            est_total_optimized_ns,
            nodes,
        }
    }
}

fn resolve_sheet(qual: &SheetQual, current: SheetId, view: &dyn WorkbookView) -> SheetId {
    match qual {
        SheetQual::Local => current,
        SheetQual::Named(name) => view.sheet_id_by_name(name).unwrap_or(current),
    }
}

fn expr_is_volatile(expr: &Expr) -> bool {
    match expr {
        Expr::Call(name, args) => {
            let u = name.to_ascii_uppercase();
            if matches!(
                u.as_str(),
                "NOW"
                    | "TODAY"
                    | "RAND"
                    | "RANDBETWEEN"
                    | "RANDARRAY"
                    | "OFFSET"
                    | "INDIRECT"
                    | "INFO"
                    | "CELL"
            ) {
                return true;
            }
            args.iter().any(expr_is_volatile)
        }
        Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e)
        | Expr::Paren(e)
        | Expr::ImplicitIntersect(e) => expr_is_volatile(e),
        Expr::Binary(_, lhs, rhs) | Expr::RefIntersect(lhs, rhs) | Expr::DynamicRange(lhs, rhs) => {
            expr_is_volatile(lhs) || expr_is_volatile(rhs)
        }
        Expr::ArrayLit(rows) => rows.iter().any(|r| r.iter().any(expr_is_volatile)),
        _ => false,
    }
}

fn extract_lookup_col_range(
    expr: &Expr,
    current_sheet: SheetId,
    view: &dyn WorkbookView,
) -> Option<(SheetId, u16, u32, u32)> {
    match expr {
        Expr::Range(sheet, start, end) => {
            let sid = resolve_sheet(sheet, current_sheet, view);
            let min_c = start.addr.col.min(end.addr.col);
            Some((
                sid,
                min_c,
                start.addr.row.min(end.addr.row),
                start.addr.row.max(end.addr.row),
            ))
        }
        Expr::FullColRange(sheet, start_col, end_col) => {
            let sid = resolve_sheet(sheet, current_sheet, view);
            let min_c = (*start_col).min(*end_col);
            Some((sid, min_c, 1, EXCEL_MAX_ROWS))
        }
        _ => None,
    }
}

fn collect_lookup_ranges(
    expr: &Expr,
    current_sheet: SheetId,
    view: &dyn WorkbookView,
    out: &mut BTreeMap<(SheetId, u16, u32, u32), usize>,
) {
    match expr {
        Expr::Call(name, args) => {
            let u = name.to_ascii_uppercase();
            if matches!(
                u.as_str(),
                "XLOOKUP" | "_XLFN.XLOOKUP" | "XMATCH" | "_XLFN.XMATCH" | "VLOOKUP" | "MATCH"
            ) {
                if let Some(arg1) = args.get(1) {
                    if let Some(key) = extract_lookup_col_range(arg1, current_sheet, view) {
                        *out.entry(key).or_insert(0) += 1;
                    }
                }
            }
            for a in args {
                collect_lookup_ranges(a, current_sheet, view, out);
            }
        }
        Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e)
        | Expr::Paren(e)
        | Expr::ImplicitIntersect(e) => {
            collect_lookup_ranges(e, current_sheet, view, out);
        }
        Expr::Binary(_, lhs, rhs) => {
            collect_lookup_ranges(lhs, current_sheet, view, out);
            collect_lookup_ranges(rhs, current_sheet, view, out);
        }
        _ => {}
    }
}

fn collect_cse_subexprs(
    expr: &Expr,
    coord: PackedCoord,
    view: &dyn WorkbookView,
    cm: &CostModel,
    out: &mut HashMap<u64, (usize, PackedCoord, f64)>,
) {
    if let Expr::Call(name, args) = expr {
        let u = name.to_ascii_uppercase();
        if matches!(
            u.as_str(),
            "SUM"
                | "AVERAGE"
                | "MEDIAN"
                | "COUNTIF"
                | "SUMIF"
                | "SUMIFS"
                | "COUNTIFS"
                | "FILTER"
                | "UNIQUE"
                | "SORT"
        ) {
            if let Some(fp) =
                fingerprint_pure_expr(expr, coord.sheet(), &|s| view.sheet_id_by_name(s))
            {
                let est_unit = estimate_range_scan_cost(args, coord.sheet(), view, cm).max(200.0);
                let entry = out.entry(fp).or_insert((0, coord, est_unit));
                entry.0 += 1;
            }
        }
        for a in args {
            collect_cse_subexprs(a, coord, view, cm, out);
        }
    } else if let Expr::Binary(_, lhs, rhs) = expr {
        collect_cse_subexprs(lhs, coord, view, cm, out);
        collect_cse_subexprs(rhs, coord, view, cm, out);
    } else if let Expr::UnaryNeg(e) | Expr::UnaryPlus(e) | Expr::Percent(e) | Expr::Paren(e) = expr
    {
        collect_cse_subexprs(e, coord, view, cm, out);
    }
}

fn estimate_range_scan_cost(
    args: &[Expr],
    current_sheet: SheetId,
    view: &dyn WorkbookView,
    cm: &CostModel,
) -> f64 {
    let mut cells = 0u64;
    for a in args {
        match a {
            Expr::Range(_, start, end) => {
                let rows = start.addr.row.abs_diff(end.addr.row) as u64 + 1;
                let cols = start.addr.col.abs_diff(end.addr.col) as u64 + 1;
                cells = cells.saturating_add(rows.saturating_mul(cols));
            }
            Expr::FullColRange(sheet, start_col, end_col) => {
                let sid = resolve_sheet(sheet, current_sheet, view);
                let rows = view
                    .sheet(sid)
                    .and_then(|s| s.extent())
                    .map(|e| e.max_row as u64)
                    .unwrap_or(64);
                let cols = (*start_col).abs_diff(*end_col) as u64 + 1;
                cells = cells.saturating_add(rows.saturating_mul(cols));
            }
            _ => {}
        }
    }
    (cells as f64) * cm.seq_scan_per_cell_ns
}

#[allow(clippy::too_many_arguments)]
fn analyze_formula_ops(
    expr: &Expr,
    current_sheet: SheetId,
    view: &dyn WorkbookView,
    cm: &CostModel,
    idx_decisions: &HashMap<(SheetId, u16, u32, u32), LookupIndexPlan>,
    cse_counts: &HashMap<u64, (usize, PackedCoord, f64)>,
    ops: &mut Vec<PhysicalOperator>,
    naive_ns: &mut f64,
    opt_ns: &mut f64,
    extent_pruned_refs: &mut usize,
    total_cells_pruned: &mut u64,
    zone_map_pushdowns: &mut usize,
) {
    match expr {
        Expr::FullColRange(sheet, start_col, end_col) => {
            let sid = resolve_sheet(sheet, current_sheet, view);
            let cols = (*start_col).abs_diff(*end_col) as u64 + 1;
            let pruned_rows = view
                .sheet(sid)
                .and_then(|s| s.extent())
                .map(|e| e.max_row.saturating_sub(e.min_row) + 1)
                .unwrap_or(0);
            let eliminated =
                (EXCEL_MAX_ROWS.saturating_sub(pruned_rows) as u64).saturating_mul(cols);
            *extent_pruned_refs += 1;
            *total_cells_pruned = total_cells_pruned.saturating_add(eliminated);
            *naive_ns += (EXCEL_MAX_ROWS as f64) * (cols as f64) * cm.seq_scan_per_cell_ns;
            *opt_ns += (pruned_rows as f64) * (cols as f64) * cm.seq_scan_per_cell_ns;
            ops.push(PhysicalOperator::ExtentPrunedScan {
                logical_rows: EXCEL_MAX_ROWS,
                pruned_rows,
                cells_eliminated: eliminated,
            });
        }
        Expr::FullRowRange(sheet, start_row, end_row) => {
            let sid = resolve_sheet(sheet, current_sheet, view);
            let rows = (*start_row).abs_diff(*end_row) as u64 + 1;
            let pruned_cols = view
                .sheet(sid)
                .and_then(|s| s.extent())
                .map(|e| e.max_col.saturating_sub(e.min_col) + 1)
                .unwrap_or(0) as u64;
            let eliminated =
                ((EXCEL_MAX_COLS as u64).saturating_sub(pruned_cols)).saturating_mul(rows);
            *extent_pruned_refs += 1;
            *total_cells_pruned = total_cells_pruned.saturating_add(eliminated);
            *naive_ns += (EXCEL_MAX_COLS as f64) * (rows as f64) * cm.seq_scan_per_cell_ns;
            *opt_ns += (pruned_cols as f64) * (rows as f64) * cm.seq_scan_per_cell_ns;
            ops.push(PhysicalOperator::ExtentPrunedScan {
                logical_rows: EXCEL_MAX_COLS as u32,
                pruned_rows: pruned_cols as u32,
                cells_eliminated: eliminated,
            });
        }
        Expr::Call(name, args) => {
            let u = name.to_ascii_uppercase();
            if let Some(fp) =
                fingerprint_pure_expr(expr, current_sheet, &|s| view.sheet_id_by_name(s))
            {
                if let Some(&(cnt, _, _)) = cse_counts.get(&fp) {
                    if cnt >= 2 {
                        ops.push(PhysicalOperator::CseSharedNode {
                            fingerprint: fp,
                            shared_consumers: cnt,
                        });
                    }
                }
            }
            if matches!(
                u.as_str(),
                "SUM"
                    | "AVERAGE"
                    | "MIN"
                    | "MAX"
                    | "COUNT"
                    | "SUMIF"
                    | "COUNTIF"
                    | "SUMIFS"
                    | "COUNTIFS"
            ) {
                let pred_pushed = u.ends_with("IF") || u.ends_with("IFS");
                for a in args {
                    if let Expr::Range(_, start, end) = a {
                        let rows = start.addr.row.abs_diff(end.addr.row) + 1;
                        let cols = start.addr.col.abs_diff(end.addr.col) + 1;
                        let stripes = ((rows + 63) >> 6) * (cols as u32);
                        let super_stripes = (rows >> 12) * (cols as u32);
                        *naive_ns += (rows as f64) * (cols as f64) * cm.seq_scan_per_cell_ns;
                        let stripe_cost = if super_stripes > 0 {
                            (super_stripes as f64) * cm.super_stripe_probe_ns
                                + ((stripes % 64) as f64) * cm.zone_stripe_probe_ns
                        } else {
                            (stripes as f64) * cm.zone_stripe_probe_ns
                        };
                        *opt_ns += stripe_cost;
                        *zone_map_pushdowns += 1;
                        ops.push(PhysicalOperator::ZoneMapPushdown {
                            stripes,
                            super_stripes,
                            predicate_pushed: pred_pushed,
                        });
                    }
                }
            }
            if matches!(
                u.as_str(),
                "XLOOKUP" | "_XLFN.XLOOKUP" | "XMATCH" | "_XLFN.XMATCH" | "VLOOKUP" | "MATCH"
            ) {
                if let Some(arg1) = args.get(1) {
                    if let Some((sid, col, r1, r2)) =
                        extract_lookup_col_range(arg1, current_sheet, view)
                    {
                        let (pruned_r1, pruned_r2) = view
                            .sheet(sid)
                            .and_then(|s| s.extent())
                            .map(|e| (r1.max(e.min_row), r2.min(e.max_row)))
                            .unwrap_or((r1, r2));
                        if let Some(dec) = idx_decisions.get(&(sid, col, pruned_r1, pruned_r2)) {
                            *naive_ns +=
                                (dec.populated_rows as f64) * 0.5 * cm.seq_scan_per_cell_ns;
                            if dec.materialize_index {
                                *opt_ns += cm.robin_hood_probe_ns
                                    + (dec.populated_rows as f64 * cm.robin_hood_build_per_row_ns)
                                        / (dec.probe_count.max(1) as f64);
                                ops.push(PhysicalOperator::RobinHoodIndexProbe {
                                    range_rows: dec.populated_rows,
                                    amortized_probes: dec.probe_count,
                                    est_memory_bytes: dec.est_memory_bytes,
                                });
                            } else {
                                *opt_ns +=
                                    (dec.populated_rows as f64) * 0.5 * cm.seq_scan_per_cell_ns;
                                ops.push(PhysicalOperator::BitsetSequentialScan {
                                    range_rows: dec.populated_rows,
                                    reason: dec
                                        .skip_reason
                                        .unwrap_or(IndexSkipReason::BelowMinAmortizedProbes),
                                });
                            }
                        }
                    }
                }
            }
            for a in args {
                analyze_formula_ops(
                    a,
                    current_sheet,
                    view,
                    cm,
                    idx_decisions,
                    cse_counts,
                    ops,
                    naive_ns,
                    opt_ns,
                    extent_pruned_refs,
                    total_cells_pruned,
                    zone_map_pushdowns,
                );
            }
        }
        Expr::Binary(_, lhs, rhs) => {
            analyze_formula_ops(
                lhs,
                current_sheet,
                view,
                cm,
                idx_decisions,
                cse_counts,
                ops,
                naive_ns,
                opt_ns,
                extent_pruned_refs,
                total_cells_pruned,
                zone_map_pushdowns,
            );
            analyze_formula_ops(
                rhs,
                current_sheet,
                view,
                cm,
                idx_decisions,
                cse_counts,
                ops,
                naive_ns,
                opt_ns,
                extent_pruned_refs,
                total_cells_pruned,
                zone_map_pushdowns,
            );
        }
        Expr::UnaryNeg(e)
        | Expr::UnaryPlus(e)
        | Expr::Percent(e)
        | Expr::Paren(e)
        | Expr::ImplicitIntersect(e) => {
            analyze_formula_ops(
                e,
                current_sheet,
                view,
                cm,
                idx_decisions,
                cse_counts,
                ops,
                naive_ns,
                opt_ns,
                extent_pruned_refs,
                total_cells_pruned,
                zone_map_pushdowns,
            );
        }
        _ => {}
    }
}

/// Convenience helper for verifying cell address formatting inside optimizer diagnostics.
pub fn format_plan_coord(coord: PackedCoord) -> String {
    let a: CellAddr = coord.addr();
    format!("Sheet#{}!{}", coord.sheet().0, a.to_a1())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse_formula;
    use xlsx6_grid::{CellRect, CellValue, SparseSheet, StoredCell, StyleId};

    struct TestView(SparseSheet);
    impl WorkbookView for TestView {
        fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
            (id == SheetId(0)).then_some(&self.0)
        }
        fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
            self.0.name.eq_ignore_ascii_case(name).then_some(SheetId(0))
        }
        fn resolve_defined_name(&self, _: &str) -> Option<(SheetId, CellRect)> {
            None
        }
    }

    #[test]
    fn cost_optimizer_makes_tradeoff_aware_index_and_pruning_decisions() {
        let mut sheet = SparseSheet::new("Data");
        for r in 1..=500u32 {
            sheet.set_cell(
                CellAddr { row: r, col: 1 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(r as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
            sheet.set_cell(
                CellAddr { row: r, col: 2 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number((r * 10) as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }

        let mut asts = HashMap::new();
        let mut dag = DepGraph::new();
        // 20 XLOOKUP formulas hitting A1:A500 -> should materialize RobinHoodIndex
        for r in 1..=20u32 {
            let f = format!("=XLOOKUP({}, A1:A500, B1:B500)", r * 10);
            let expr = parse_formula(&f).unwrap();
            let c = PackedCoord::pack(SheetId(0), r, 3, false, false).unwrap();
            dag.bind_expr(c, &expr, &|_| Some(SheetId(0)), &|_| None);
            asts.insert(c, expr);
        }
        // Full-column A:A sum -> should trigger ExtentPrunedScan + ZoneMapPushdown + CSE
        for r in 1..=3u32 {
            let expr = parse_formula("=SUM(A:A)").unwrap();
            let c = PackedCoord::pack(SheetId(0), r, 4, false, false).unwrap();
            dag.bind_expr(c, &expr, &|_| Some(SheetId(0)), &|_| None);
            asts.insert(c, expr);
        }

        let view = TestView(sheet);
        let opt = CalcQueryOptimizer::default();
        let plan = opt.build_plan(&view, &asts, &dag);
        assert_eq!(plan.total_formulas, 23);
        assert!(plan.extent_pruned_refs >= 3);
        assert!(plan.total_cells_pruned > 3_000_000);
        assert!(plan.index_decisions.iter().any(|d| d.materialize_index));
        assert!(!plan.cse_clusters.is_empty());
        assert!(plan.estimated_speedup() > 5.0);
        let txt = plan.explain_text();
        assert!(txt.contains("BUILD RobinHoodIndex"));
        assert!(plan.explain_json().contains("\"materialize_index\":true"));

        // Under tiny memory budget (128 bytes), optimizer MUST skip index due to MemoryBudgetExceeded!
        let tight = CalcQueryOptimizer::new(CostModel::memory_constrained(128));
        let tight_plan = tight.build_plan(&view, &asts, &dag);
        assert!(tight_plan
            .index_decisions
            .iter()
            .all(|d| !d.materialize_index
                && d.skip_reason == Some(IndexSkipReason::MemoryBudgetExceeded)));
    }
}
