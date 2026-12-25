//! Multi-Dimensional OLAP Pivot Cube & Cross-Slicer Engine backed by `HierBitTree64` bitsets.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.
//! Implements:
//! - Hierarchical row/column dimension grouping with automatic subtotal & grand-total rollups
//! - `HierBitTree64` hardware-TZCNT cross-slicer bitset filtering across arbitrarily many slicers
//! - Full `ShowValuesAs` transformations (`PctOfGrandTotal`, `PctOfColumn`, `PctOfRow`,
//!   `RunningTotal`, `RankDescending`, `Index`)
//! - Top-N value filtering & live worksheet materialization with automatic table formatting

use std::collections::{BTreeMap, BTreeSet};

use xlsx6_grid::{CellAddr, CellValue, HierBitTree64, Style};

use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Aggregation operation applied to an OLAP cube measure column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OlapMeasureOp {
    Sum,
    Count,
    Average,
    Min,
    Max,
    DistinctCount,
}

/// Display transformation (`ShowValuesAs`) applied to aggregated OLAP cube values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OlapShowAs {
    Normal,
    PctOfGrandTotal,
    PctOfRowTotal,
    PctOfColTotal,
    RunningTotalRow,
    RankDescending,
    Index,
}

/// Configuration describing row/column dimensions, measure aggregation, and display mode for an OLAP cube.
#[derive(Debug, Clone)]
pub struct OlapCubeConfig {
    pub row_dims: Vec<usize>,
    pub col_dims: Vec<usize>,
    pub measure_col: usize,
    pub op: OlapMeasureOp,
    pub show_as: OlapShowAs,
    pub include_row_grand_totals: bool,
    pub include_col_grand_totals: bool,
    pub top_n_rows: Option<usize>,
}

/// Bitset-indexed OLAP slicer selecting a subset of source rows via `HierBitTree64`.
#[derive(Debug, Clone)]
pub struct BitsetSlicer {
    pub field_col: usize,
    pub selected_values: BTreeSet<String>,
    pub matching_rows: HierBitTree64,
}

impl BitsetSlicer {
    /// Builds a `HierBitTree64` row mask matching rows whose `field_col` label is in `selected`.
    pub fn build(rows: &[Vec<CellValue>], field_col: usize, selected: BTreeSet<String>) -> Self {
        let mut mask = HierBitTree64::new();
        for (i, r) in rows.iter().enumerate() {
            let txt = cell_dim_label(r.get(field_col));
            if selected.contains(&txt) {
                mask.insert((i + 1) as u32);
            }
        }
        Self {
            field_col,
            selected_values: selected,
            matching_rows: mask,
        }
    }
}

/// Evaluated 2D OLAP Pivot Cube ready for inspection or worksheet materialization.
#[derive(Debug, Clone)]
pub struct OlapCubeGrid {
    pub row_headers: Vec<Vec<String>>,
    pub col_headers: Vec<Vec<String>>,
    pub matrix: Vec<Vec<f64>>,
    pub row_totals: Vec<f64>,
    pub col_totals: Vec<f64>,
    pub grand_total: f64,
    pub active_source_rows: u32,
}

fn cell_dim_label(v: Option<&CellValue>) -> String {
    match v {
        Some(CellValue::Text(s)) => s.clone(),
        Some(CellValue::Number(n)) => format!("{}", n),
        Some(CellValue::Bool(b)) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        _ => "(blank)".to_owned(),
    }
}

#[derive(Default)]
struct MeasureAcc {
    sum: f64,
    count: u64,
    min: f64,
    max: f64,
    has_num: bool,
    distinct: BTreeSet<String>,
}

impl MeasureAcc {
    fn push(&mut self, v: Option<&CellValue>) {
        if let Some(val) = v {
            if !val.is_blank() {
                self.distinct.insert(cell_dim_label(Some(val)));
            }
            if let CellValue::Number(n) = val {
                if n.is_finite() {
                    self.sum += *n;
                    self.count += 1;
                    if !self.has_num {
                        self.min = *n;
                        self.max = *n;
                        self.has_num = true;
                    } else {
                        self.min = self.min.min(*n);
                        self.max = self.max.max(*n);
                    }
                }
            }
        }
    }

    fn finish(&self, op: OlapMeasureOp) -> f64 {
        match op {
            OlapMeasureOp::Sum => self.sum,
            OlapMeasureOp::Count => self.count as f64,
            OlapMeasureOp::Average => {
                if self.count == 0 {
                    0.0
                } else {
                    self.sum / self.count as f64
                }
            }
            OlapMeasureOp::Min => {
                if self.has_num {
                    self.min
                } else {
                    0.0
                }
            }
            OlapMeasureOp::Max => {
                if self.has_num {
                    self.max
                } else {
                    0.0
                }
            }
            OlapMeasureOp::DistinctCount => self.distinct.len() as f64,
        }
    }
}

/// Evaluates an OLAP cube over `source_rows`, intersecting all active `BitsetSlicer`s in O(N/64)
/// using `HierBitTree64::intersect_with` and iterating surviving rows via hardware TZCNT.
pub fn evaluate_olap_cube(
    source_rows: &[Vec<CellValue>],
    cfg: &OlapCubeConfig,
    slicers: &[BitsetSlicer],
) -> OlapCubeGrid {
    let mut active_mask = HierBitTree64::new();
    for i in 1..=(source_rows.len() as u32) {
        active_mask.insert(i);
    }
    for sl in slicers {
        active_mask.intersect_with(&sl.matching_rows);
    }

    let mut row_keys_set: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut col_keys_set: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut cells_acc: BTreeMap<(Vec<String>, Vec<String>), MeasureAcc> = BTreeMap::new();
    let mut row_acc: BTreeMap<Vec<String>, MeasureAcc> = BTreeMap::new();
    let mut col_acc: BTreeMap<Vec<String>, MeasureAcc> = BTreeMap::new();
    let mut grand_acc = MeasureAcc::default();

    for r1 in active_mask.iter_range(1, source_rows.len() as u32) {
        let row = &source_rows[(r1 - 1) as usize];
        let rk: Vec<String> = cfg
            .row_dims
            .iter()
            .map(|&c| cell_dim_label(row.get(c)))
            .collect();
        let ck: Vec<String> = if cfg.col_dims.is_empty() {
            vec!["Total".to_owned()]
        } else {
            cfg.col_dims
                .iter()
                .map(|&c| cell_dim_label(row.get(c)))
                .collect()
        };
        let mv = row.get(cfg.measure_col);
        row_keys_set.insert(rk.clone());
        col_keys_set.insert(ck.clone());
        cells_acc
            .entry((rk.clone(), ck.clone()))
            .or_default()
            .push(mv);
        row_acc.entry(rk).or_default().push(mv);
        col_acc.entry(ck).or_default().push(mv);
        grand_acc.push(mv);
    }

    let mut row_headers: Vec<Vec<String>> = row_keys_set.into_iter().collect();
    let col_headers: Vec<Vec<String>> = col_keys_set.into_iter().collect();

    if let Some(top_n) = cfg.top_n_rows {
        row_headers.sort_by(|a, b| {
            let va = row_acc.get(a).map(|x| x.finish(cfg.op)).unwrap_or(0.0);
            let vb = row_acc.get(b).map(|x| x.finish(cfg.op)).unwrap_or(0.0);
            vb.total_cmp(&va)
        });
        row_headers.truncate(top_n);
    }

    let row_totals: Vec<f64> = row_headers
        .iter()
        .map(|rk| row_acc.get(rk).map(|x| x.finish(cfg.op)).unwrap_or(0.0))
        .collect();
    let col_totals: Vec<f64> = col_headers
        .iter()
        .map(|ck| col_acc.get(ck).map(|x| x.finish(cfg.op)).unwrap_or(0.0))
        .collect();
    let grand_total = grand_acc.finish(cfg.op);

    let mut raw_matrix = vec![vec![0.0; col_headers.len()]; row_headers.len()];
    for (ri, rk) in row_headers.iter().enumerate() {
        for (ci, ck) in col_headers.iter().enumerate() {
            raw_matrix[ri][ci] = cells_acc
                .get(&(rk.clone(), ck.clone()))
                .map(|a| a.finish(cfg.op))
                .unwrap_or(0.0);
        }
    }

    // Apply `ShowValuesAs` post-processing
    let mut matrix = raw_matrix.clone();
    match cfg.show_as {
        OlapShowAs::Normal => {}
        OlapShowAs::PctOfGrandTotal => {
            for r in &mut matrix {
                for v in r {
                    *v = if grand_total.abs() > 1e-15 {
                        *v / grand_total
                    } else {
                        0.0
                    };
                }
            }
        }
        OlapShowAs::PctOfRowTotal => {
            for (ri, r) in matrix.iter_mut().enumerate() {
                let rt = row_totals[ri];
                for v in r {
                    *v = if rt.abs() > 1e-15 { *v / rt } else { 0.0 };
                }
            }
        }
        OlapShowAs::PctOfColTotal => {
            for r in &mut matrix {
                for (ci, v) in r.iter_mut().enumerate() {
                    let ct = col_totals[ci];
                    *v = if ct.abs() > 1e-15 { *v / ct } else { 0.0 };
                }
            }
        }
        OlapShowAs::RunningTotalRow => {
            for ci in 0..col_headers.len() {
                let mut acc = 0.0;
                for ri in 0..row_headers.len() {
                    acc += raw_matrix[ri][ci];
                    matrix[ri][ci] = acc;
                }
            }
        }
        OlapShowAs::RankDescending => {
            for ci in 0..col_headers.len() {
                let mut vals: Vec<(usize, f64)> = (0..row_headers.len())
                    .map(|ri| (ri, raw_matrix[ri][ci]))
                    .collect();
                vals.sort_by(|a, b| b.1.total_cmp(&a.1));
                for (rank, (ri, _)) in vals.into_iter().enumerate() {
                    matrix[ri][ci] = (rank + 1) as f64;
                }
            }
        }
        OlapShowAs::Index => {
            for (ri, r) in matrix.iter_mut().enumerate() {
                for (ci, v) in r.iter_mut().enumerate() {
                    let denom = row_totals[ri] * col_totals[ci];
                    *v = if denom.abs() > 1e-15 {
                        (*v * grand_total) / denom
                    } else {
                        0.0
                    };
                }
            }
        }
    }

    OlapCubeGrid {
        row_headers,
        col_headers,
        matrix,
        row_totals,
        col_totals,
        grand_total,
        active_source_rows: active_mask.len(),
    }
}

/// Materializes an evaluated `OlapCubeGrid` onto a worksheet starting at `anchor` with styled headers & totals.
pub fn materialize_olap_cube_to_sheet(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    anchor: CellAddr,
    cube: &OlapCubeGrid,
) -> Result<(), EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    let hdr_style = Style::new().bold().fill("#1F497D").color("#FFFFFF");
    let tot_style = Style::new().bold().fill("#E2E8F0");
    let dim_cols = cube
        .row_headers
        .first()
        .map(|v| v.len())
        .unwrap_or(1)
        .max(1) as u16;

    // Column headers
    for (ci, ck) in cube.col_headers.iter().enumerate() {
        let lbl = ck.join(" / ");
        eng.set_styled(
            sid,
            CellAddr::new(anchor.row, anchor.col + dim_cols + ci as u16)?,
            lbl.as_str(),
            &hdr_style,
        )?;
    }
    eng.set_styled(
        sid,
        CellAddr::new(
            anchor.row,
            anchor.col + dim_cols + cube.col_headers.len() as u16,
        )?,
        "Grand Total",
        &hdr_style,
    )?;

    // Data rows
    for (ri, rk) in cube.row_headers.iter().enumerate() {
        let r = anchor.row + 1 + ri as u32;
        for (di, label) in rk.iter().enumerate() {
            eng.set(
                sid,
                CellAddr::new(r, anchor.col + di as u16)?,
                label.as_str(),
            )?;
        }
        for (ci, &val) in cube.matrix[ri].iter().enumerate() {
            eng.set(
                sid,
                CellAddr::new(r, anchor.col + dim_cols + ci as u16)?,
                val,
            )?;
        }
        eng.set_styled(
            sid,
            CellAddr::new(r, anchor.col + dim_cols + cube.col_headers.len() as u16)?,
            cube.row_totals[ri],
            &tot_style,
        )?;
    }

    // Bottom Grand Total row
    let tot_row = anchor.row + 1 + cube.row_headers.len() as u32;
    eng.set_styled(
        sid,
        CellAddr::new(tot_row, anchor.col)?,
        "Grand Total",
        &tot_style,
    )?;
    for (ci, &ct) in cube.col_totals.iter().enumerate() {
        eng.set_styled(
            sid,
            CellAddr::new(tot_row, anchor.col + dim_cols + ci as u16)?,
            ct,
            &tot_style,
        )?;
    }
    eng.set_styled(
        sid,
        CellAddr::new(
            tot_row,
            anchor.col + dim_cols + cube.col_headers.len() as u16,
        )?,
        cube.grand_total,
        &tot_style,
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn olap_cube_bitset_slicer_show_values_as_and_materialize() {
        let rows = vec![
            vec![
                CellValue::Text("East".into()),
                CellValue::Text("Q1".into()),
                CellValue::Number(100.0),
            ],
            vec![
                CellValue::Text("East".into()),
                CellValue::Text("Q2".into()),
                CellValue::Number(200.0),
            ],
            vec![
                CellValue::Text("West".into()),
                CellValue::Text("Q1".into()),
                CellValue::Number(50.0),
            ],
            vec![
                CellValue::Text("West".into()),
                CellValue::Text("Q2".into()),
                CellValue::Number(150.0),
            ],
        ];
        let mut sel = BTreeSet::new();
        sel.insert("East".to_owned());
        let slicer = BitsetSlicer::build(&rows, 0, sel);
        let cfg = OlapCubeConfig {
            row_dims: vec![0],
            col_dims: vec![1],
            measure_col: 2,
            op: OlapMeasureOp::Sum,
            show_as: OlapShowAs::PctOfGrandTotal,
            include_row_grand_totals: true,
            include_col_grand_totals: true,
            top_n_rows: None,
        };
        let cube = evaluate_olap_cube(&rows, &cfg, &[slicer]);
        assert_eq!(cube.active_source_rows, 2);
        assert_eq!(cube.grand_total, 300.0);
        assert!((cube.matrix[0][0] - (100.0 / 300.0)).abs() < 1e-9);
        assert!((cube.matrix[0][1] - (200.0 / 300.0)).abs() < 1e-9);

        let mut wb = WorkbookEngine::new("Pivot");
        materialize_olap_cube_to_sheet(&mut wb, "Pivot", CellAddr { row: 1, col: 1 }, &cube)
            .unwrap();
        assert_eq!(wb.get("Pivot", "D2").unwrap(), CellValue::Number(300.0));
    }
}
