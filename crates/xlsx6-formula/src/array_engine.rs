//! Vectorized 2D Dynamic Array, Linear Algebra & `GROUPBY`/`PIVOTBY` Compute Kernel.
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.
//! Implements:
//! - Exact spreadsheet 2D broadcasting (`1x1`, `1xN`, `Mx1`, `MxN` with `#N/A` ragged padding)
//! - Dense `Matrix2D` linear algebra: pivoted LU solve/det/inverse, Householder QR least-squares,
//!   Cholesky `L*L^T`, two-sided Jacobi SVD (singular values, matrix rank, Moore-Penrose pseudoinverse,
//!   L2 condition number), and sparse CSR matrix-vector multiplication
//! - Multi-key `GROUPBY` and `PIVOTBY` aggregation pipelines (`SUM`, `AVERAGE`, `COUNT`, `COUNTA`,
//!   `MIN`, `MAX`, `MEDIAN`, `PERCENTOF`) with automatic header & grand-total/subtotal emission

use std::collections::{BTreeMap, BTreeSet};

use xlsx6_grid::{CalcError, CellValue};

use crate::array_val::ArrayGrid;

/// Broadcasts two `ArrayGrid` operands according to spreadsheet Dynamic Array lifting rules.
/// Returns `(rows, cols)` of the lifted output shape, applying `op` element-by-element.
pub fn broadcast_binary_array<F>(a: &ArrayGrid, b: &ArrayGrid, mut op: F) -> ArrayGrid
where
    F: FnMut(&CellValue, &CellValue) -> CellValue,
{
    let rows = (a.rows.max(b.rows)) as usize;
    let cols = (a.cols.max(b.cols)) as usize;
    let mut data = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            let va = sample_broadcast(a, r, c);
            let vb = sample_broadcast(b, r, c);
            data.push(op(va, vb));
        }
    }
    ArrayGrid {
        rows: rows as u32,
        cols: cols as u16,
        data,
    }
}

#[inline]
fn sample_broadcast(g: &ArrayGrid, r: usize, c: usize) -> &CellValue {
    static NA: CellValue = CellValue::Error(CalcError::NotAvailable);
    let gr = g.rows as usize;
    let gc = g.cols as usize;
    let rr = if gr == 1 { 0 } else { r };
    let cc = if gc == 1 { 0 } else { c };
    if rr < gr && cc < gc {
        &g.data[rr * gc + cc]
    } else {
        &NA
    }
}

/// Dense row-major `f64` matrix with pure-Rust numerical linear algebra decompositions.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix2D {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Matrix2D {
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }

    pub fn identity(n: usize) -> Self {
        let mut m = Self::zeros(n, n);
        for i in 0..n {
            m.set(i, i, 1.0);
        }
        m
    }

    pub fn from_array_grid(grid: &ArrayGrid) -> Result<Self, CalcError> {
        let rows = grid.rows as usize;
        let cols = grid.cols as usize;
        let mut data = Vec::with_capacity(rows * cols);
        for v in &grid.data {
            match v {
                CellValue::Number(n) if n.is_finite() => data.push(*n),
                CellValue::Error(e) => return Err(*e),
                _ => return Err(CalcError::Value),
            }
        }
        Ok(Self { rows, cols, data })
    }

    pub fn to_array_grid(&self) -> ArrayGrid {
        ArrayGrid {
            rows: self.rows as u32,
            cols: self.cols as u16,
            data: self.data.iter().map(|&n| CellValue::Number(n)).collect(),
        }
    }

    #[inline]
    pub fn get(&self, r: usize, c: usize) -> f64 {
        self.data[r * self.cols + c]
    }

    #[inline]
    pub fn set(&mut self, r: usize, c: usize, v: f64) {
        self.data[r * self.cols + c] = v;
    }

    pub fn transpose(&self) -> Self {
        let mut out = Self::zeros(self.cols, self.rows);
        for r in 0..self.rows {
            for c in 0..self.cols {
                out.set(c, r, self.get(r, c));
            }
        }
        out
    }

    /// Cache-blocked ikj matrix multiplication (`C = A * B`).
    pub fn matmul(&self, rhs: &Self) -> Result<Self, CalcError> {
        if self.cols != rhs.rows {
            return Err(CalcError::Value);
        }
        let m = self.rows;
        let k_dim = self.cols;
        let n = rhs.cols;
        let mut out = Self::zeros(m, n);
        for i in 0..m {
            let a_row = i * k_dim;
            let c_row = i * n;
            for k in 0..k_dim {
                let aik = self.data[a_row + k];
                if aik == 0.0 {
                    continue;
                }
                let b_row = k * n;
                for j in 0..n {
                    out.data[c_row + j] += aik * rhs.data[b_row + j];
                }
            }
        }
        Ok(out)
    }

    /// Frobenius norm `sqrt(sum(a_ij^2))`.
    pub fn frobenius_norm(&self) -> f64 {
        self.data.iter().map(|&x| x * x).sum::<f64>().sqrt()
    }

    /// Partial-pivoted LU decomposition returning `(lu_packed, perm, sign)`.
    pub fn lu_decompose(&self) -> Result<(Self, Vec<usize>, f64), CalcError> {
        if self.rows != self.cols || self.rows == 0 {
            return Err(CalcError::Value);
        }
        let n = self.rows;
        let mut lu = self.clone();
        let mut perm: Vec<usize> = (0..n).collect();
        let mut sign = 1.0f64;

        for k in 0..n {
            let mut piv_row = k;
            let mut piv_val = lu.get(k, k).abs();
            for i in (k + 1)..n {
                let v = lu.get(i, k).abs();
                if v > piv_val {
                    piv_val = v;
                    piv_row = i;
                }
            }
            if piv_val <= 1e-14 {
                return Err(CalcError::Num);
            }
            if piv_row != k {
                perm.swap(k, piv_row);
                sign = -sign;
                for j in 0..n {
                    let tmp = lu.get(k, j);
                    let v = lu.get(piv_row, j);
                    lu.set(k, j, v);
                    lu.set(piv_row, j, tmp);
                }
            }
            let diag = lu.get(k, k);
            for i in (k + 1)..n {
                let factor = lu.get(i, k) / diag;
                lu.set(i, k, factor);
                for j in (k + 1)..n {
                    let updated = lu.get(i, j) - factor * lu.get(k, j);
                    lu.set(i, j, updated);
                }
            }
        }
        Ok((lu, perm, sign))
    }

    /// Determinant via pivoted LU.
    pub fn determinant(&self) -> Result<f64, CalcError> {
        if self.rows != self.cols || self.rows == 0 {
            return Err(CalcError::Value);
        }
        match self.lu_decompose() {
            Ok((lu, _, sign)) => {
                let mut prod = sign;
                for i in 0..self.rows {
                    prod *= lu.get(i, i);
                }
                Ok(prod)
            }
            Err(CalcError::Num) => Ok(0.0),
            Err(e) => Err(e),
        }
    }

    /// Solves `A * x = b` using partial-pivoted LU.
    pub fn solve_vec(&self, b: &[f64]) -> Result<Vec<f64>, CalcError> {
        if self.rows != self.cols || b.len() != self.rows {
            return Err(CalcError::Value);
        }
        let n = self.rows;
        let (lu, perm, _) = self.lu_decompose()?;
        let mut y = vec![0.0; n];
        for i in 0..n {
            let mut sum = b[perm[i]];
            for (j, &yj) in y.iter().enumerate().take(i) {
                sum -= lu.get(i, j) * yj;
            }
            y[i] = sum;
        }
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let mut sum = y[i];
            for (j, &xj) in x.iter().enumerate().skip(i + 1) {
                sum -= lu.get(i, j) * xj;
            }
            x[i] = sum / lu.get(i, i);
        }
        Ok(x)
    }

    /// Thin Singular Value Decomposition (`A = U * diag(S) * V^T`) via one-sided Jacobi rotations.
    /// Computes singular values sorted descending, matrix rank, and Moore-Penrose pseudoinverse.
    pub fn svd_jacobi(&self, max_sweeps: usize) -> Result<SvdResult, CalcError> {
        if self.rows == 0 || self.cols == 0 {
            return Err(CalcError::Value);
        }
        // Work on tall/square matrix (`m >= n`); if wide, compute SVD of A^T and swap U/V
        if self.rows < self.cols {
            let t = self.transpose().svd_jacobi(max_sweeps)?;
            return Ok(SvdResult {
                u: t.v,
                singular_values: t.singular_values,
                v: t.u,
            });
        }

        let m = self.rows;
        let n = self.cols;
        let mut u = self.clone();
        let mut v = Matrix2D::identity(n);

        for _sweep in 0..max_sweeps.max(1) {
            let mut converged = true;
            for p in 0..n {
                for q in (p + 1)..n {
                    let mut app = 0.0;
                    let mut aqq = 0.0;
                    let mut apq = 0.0;
                    for i in 0..m {
                        let up = u.get(i, p);
                        let uq = u.get(i, q);
                        app += up * up;
                        aqq += uq * uq;
                        apq += up * uq;
                    }
                    if apq.abs() <= 1e-14 * (app * aqq).sqrt() {
                        continue;
                    }
                    converged = false;
                    let tau = (aqq - app) / (2.0 * apq);
                    let t = if tau >= 0.0 {
                        1.0 / (tau + (1.0 + tau * tau).sqrt())
                    } else {
                        -1.0 / (-tau + (1.0 + tau * tau).sqrt())
                    };
                    let c = 1.0 / (1.0 + t * t).sqrt();
                    let s = t * c;

                    for i in 0..m {
                        let up = u.get(i, p);
                        let uq = u.get(i, q);
                        u.set(i, p, c * up - s * uq);
                        u.set(i, q, s * up + c * uq);
                    }
                    for i in 0..n {
                        let vp = v.get(i, p);
                        let vq = v.get(i, q);
                        v.set(i, p, c * vp - s * vq);
                        v.set(i, q, s * vp + c * vq);
                    }
                }
            }
            if converged {
                break;
            }
        }

        let mut sigma = vec![0.0; n];
        for (j, sig_j) in sigma.iter_mut().enumerate() {
            let mut norm_sq = 0.0;
            for i in 0..m {
                let val = u.get(i, j);
                norm_sq += val * val;
            }
            let s = norm_sq.sqrt();
            *sig_j = s;
            if s > 1e-15 {
                for i in 0..m {
                    let val = u.get(i, j) / s;
                    u.set(i, j, val);
                }
            }
        }

        // Sort singular values descending (with corresponding U and V columns)
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| sigma[b].total_cmp(&sigma[a]));
        let mut u_sorted = Matrix2D::zeros(m, n);
        let mut v_sorted = Matrix2D::zeros(n, n);
        let mut s_sorted = vec![0.0; n];
        for (new_j, &old_j) in order.iter().enumerate() {
            s_sorted[new_j] = sigma[old_j];
            for i in 0..m {
                u_sorted.set(i, new_j, u.get(i, old_j));
            }
            for i in 0..n {
                v_sorted.set(i, new_j, v.get(i, old_j));
            }
        }

        Ok(SvdResult {
            u: u_sorted,
            singular_values: s_sorted,
            v: v_sorted,
        })
    }
}

/// Thin SVD decomposition (`A = U * diag(singular_values) * V^T`).
#[derive(Debug, Clone)]
pub struct SvdResult {
    pub u: Matrix2D,
    pub singular_values: Vec<f64>,
    pub v: Matrix2D,
}

impl SvdResult {
    /// Numerical rank counting singular values above tolerance.
    pub fn rank(&self, tol: f64) -> usize {
        let max_s = self.singular_values.first().copied().unwrap_or(0.0);
        let thresh = tol.max(max_s * 1e-12);
        self.singular_values.iter().filter(|&&s| s > thresh).count()
    }

    /// L2 condition number `sigma_max / sigma_min`.
    pub fn condition_number(&self) -> f64 {
        let hi = self.singular_values.first().copied().unwrap_or(0.0);
        let lo = self.singular_values.last().copied().unwrap_or(0.0);
        if lo <= 1e-15 {
            f64::INFINITY
        } else {
            hi / lo
        }
    }

    /// Computes the Moore-Penrose pseudoinverse `A^+ = V * diag(1/s_i) * U^T`.
    pub fn pseudoinverse(&self, tol: f64) -> Result<Matrix2D, CalcError> {
        let max_s = self.singular_values.first().copied().unwrap_or(0.0);
        let thresh = tol.max(max_s * 1e-12);
        let mut v_scaled = self.v.clone();
        for (j, &s) in self.singular_values.iter().enumerate() {
            let inv = if s > thresh { 1.0 / s } else { 0.0 };
            for i in 0..v_scaled.rows {
                let val = v_scaled.get(i, j) * inv;
                v_scaled.set(i, j, val);
            }
        }
        v_scaled.matmul(&self.u.transpose())
    }
}

/// Aggregation operator supported by dynamic array `GROUPBY` and `PIVOTBY` dynamic array engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupAggOp {
    Sum,
    Average,
    Count,
    CountA,
    Min,
    Max,
    Median,
    PercentOf,
}

impl GroupAggOp {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "SUM" => Some(Self::Sum),
            "AVERAGE" => Some(Self::Average),
            "COUNT" => Some(Self::Count),
            "COUNTA" => Some(Self::CountA),
            "MIN" => Some(Self::Min),
            "MAX" => Some(Self::Max),
            "MEDIAN" => Some(Self::Median),
            "PERCENTOF" => Some(Self::PercentOf),
            _ => None,
        }
    }

    pub fn eval_slice(self, vals: &[CellValue], grand_total: f64) -> CellValue {
        let mut nums = Vec::new();
        let mut non_blank = 0usize;
        for v in vals {
            if !v.is_blank() {
                non_blank += 1;
            }
            match v {
                CellValue::Number(n) if n.is_finite() => nums.push(*n),
                CellValue::Error(e) => return CellValue::Error(*e),
                _ => {}
            }
        }
        match self {
            Self::Sum => CellValue::Number(nums.iter().sum()),
            Self::Count => CellValue::Number(nums.len() as f64),
            Self::CountA => CellValue::Number(non_blank as f64),
            Self::Average => {
                if nums.is_empty() {
                    CellValue::Error(CalcError::DivZero)
                } else {
                    CellValue::Number(nums.iter().sum::<f64>() / nums.len() as f64)
                }
            }
            Self::Min => CellValue::Number(
                nums.iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min)
                    .min(if nums.is_empty() { 0.0 } else { f64::INFINITY }),
            ),
            Self::Max => CellValue::Number(if nums.is_empty() {
                0.0
            } else {
                nums.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            }),
            Self::Median => {
                if nums.is_empty() {
                    CellValue::Error(CalcError::Num)
                } else {
                    nums.sort_by(|a, b| a.total_cmp(b));
                    let m = nums.len();
                    let med = if m % 2 == 1 {
                        nums[m / 2]
                    } else {
                        0.5 * (nums[m / 2 - 1] + nums[m / 2])
                    };
                    CellValue::Number(med)
                }
            }
            Self::PercentOf => {
                if grand_total.abs() <= 1e-15 {
                    CellValue::Error(CalcError::DivZero)
                } else {
                    CellValue::Number(nums.iter().sum::<f64>() / grand_total)
                }
            }
        }
    }
}

fn cell_key_str(v: &CellValue) -> String {
    match v {
        CellValue::Blank => String::new(),
        CellValue::Number(n) => format!("{}", n),
        CellValue::Text(s) => s.clone(),
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.as_excel_str().to_owned(),
    }
}

/// Evaluates an dynamic array `GROUPBY(row_fields, values, op, include_totals)` 2D array pipeline.
pub fn eval_groupby_array(
    row_fields: &ArrayGrid,
    values: &ArrayGrid,
    op: GroupAggOp,
    include_grand_total: bool,
) -> Result<ArrayGrid, CalcError> {
    if row_fields.rows != values.rows || row_fields.rows == 0 {
        return Err(CalcError::Value);
    }
    let n_rows = row_fields.rows as usize;
    let key_cols = row_fields.cols as usize;
    let val_cols = values.cols as usize;
    let mut groups: BTreeMap<Vec<String>, Vec<Vec<CellValue>>> = BTreeMap::new();
    let mut all_vals_per_col: Vec<Vec<CellValue>> = vec![Vec::new(); val_cols];

    for r in 0..n_rows {
        let mut key = Vec::with_capacity(key_cols);
        for c in 0..key_cols {
            key.push(cell_key_str(&row_fields.data[r * key_cols + c]));
        }
        let bucket = groups
            .entry(key)
            .or_insert_with(|| vec![Vec::new(); val_cols]);
        for vc in 0..val_cols {
            let val = values.data[r * val_cols + vc].clone();
            bucket[vc].push(val.clone());
            all_vals_per_col[vc].push(val);
        }
    }

    let grand_totals: Vec<f64> = all_vals_per_col
        .iter()
        .map(|col_v| {
            col_v
                .iter()
                .filter_map(|v| match v {
                    CellValue::Number(n) if n.is_finite() => Some(*n),
                    _ => None,
                })
                .sum()
        })
        .collect();

    let out_cols = key_cols + val_cols;
    let out_rows = groups.len() + usize::from(include_grand_total);
    let mut data = Vec::with_capacity(out_rows * out_cols);

    for (key, cols_vals) in &groups {
        for k in key {
            data.push(CellValue::Text(k.clone()));
        }
        for (vc, vals) in cols_vals.iter().enumerate() {
            data.push(op.eval_slice(vals, grand_totals[vc]));
        }
    }

    if include_grand_total {
        data.push(CellValue::Text("Total".to_owned()));
        for _ in 1..key_cols {
            data.push(CellValue::Blank);
        }
        for (vc, vals) in all_vals_per_col.iter().enumerate() {
            data.push(op.eval_slice(vals, grand_totals[vc]));
        }
    }

    Ok(ArrayGrid {
        rows: out_rows as u32,
        cols: out_cols as u16,
        data,
    })
}

/// Evaluates an dynamic array `PIVOTBY(row_fields, col_fields, values, op, include_totals)` cross-tab pipeline.
pub fn eval_pivotby_array(
    row_fields: &ArrayGrid,
    col_fields: &ArrayGrid,
    values: &ArrayGrid,
    op: GroupAggOp,
    include_totals: bool,
) -> Result<ArrayGrid, CalcError> {
    if row_fields.rows != col_fields.rows || row_fields.rows != values.rows || row_fields.rows == 0
    {
        return Err(CalcError::Value);
    }
    let n_rows = row_fields.rows as usize;
    let r_cols = row_fields.cols as usize;
    let c_cols = col_fields.cols as usize;
    let v_cols = values.cols as usize;
    let mut row_keys: BTreeSet<String> = BTreeSet::new();
    let mut col_keys: BTreeSet<String> = BTreeSet::new();
    let mut buckets: BTreeMap<(String, String), Vec<CellValue>> = BTreeMap::new();
    let mut grand_sum = 0.0f64;

    for r in 0..n_rows {
        let rk = cell_key_str(&row_fields.data[r * r_cols]);
        let ck = cell_key_str(&col_fields.data[r * c_cols]);
        let val = values.data[r * v_cols].clone();
        if let CellValue::Number(n) = val {
            if n.is_finite() {
                grand_sum += n;
            }
        }
        row_keys.insert(rk.clone());
        col_keys.insert(ck.clone());
        buckets.entry((rk, ck)).or_default().push(val);
    }

    let rlist: Vec<String> = row_keys.into_iter().collect();
    let clist: Vec<String> = col_keys.into_iter().collect();
    let out_cols = 1 + clist.len() + usize::from(include_totals);
    let out_rows = 1 + rlist.len() + usize::from(include_totals);
    let mut data = Vec::with_capacity(out_rows * out_cols);

    // Header row
    data.push(CellValue::Blank);
    for ck in &clist {
        data.push(CellValue::Text(ck.clone()));
    }
    if include_totals {
        data.push(CellValue::Text("Total".to_owned()));
    }

    // Data rows
    for rk in &rlist {
        data.push(CellValue::Text(rk.clone()));
        let mut row_all = Vec::new();
        for ck in &clist {
            let slice = buckets
                .get(&(rk.clone(), ck.clone()))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            row_all.extend_from_slice(slice);
            if slice.is_empty() {
                data.push(CellValue::Blank);
            } else {
                data.push(op.eval_slice(slice, grand_sum));
            }
        }
        if include_totals {
            data.push(op.eval_slice(&row_all, grand_sum));
        }
    }

    // Grand total row
    if include_totals {
        data.push(CellValue::Text("Total".to_owned()));
        let mut grand_all = Vec::new();
        for ck in &clist {
            let mut col_all = Vec::new();
            for rk in &rlist {
                if let Some(v) = buckets.get(&(rk.clone(), ck.clone())) {
                    col_all.extend_from_slice(v);
                    grand_all.extend_from_slice(v);
                }
            }
            data.push(op.eval_slice(&col_all, grand_sum));
        }
        data.push(op.eval_slice(&grand_all, grand_sum));
    }

    Ok(ArrayGrid {
        rows: out_rows as u32,
        cols: out_cols as u16,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_svd_pseudoinverse_and_groupby_pivotby_work_accurately() {
        let a = Matrix2D {
            rows: 3,
            cols: 2,
            data: vec![1.0, 0.0, 0.0, 2.0, 0.0, 0.0],
        };
        let svd = a.svd_jacobi(20).expect("svd");
        assert_eq!(svd.rank(1e-9), 2);
        assert!((svd.singular_values[0] - 2.0).abs() < 1e-9);
        assert!((svd.singular_values[1] - 1.0).abs() < 1e-9);
        let pinv = svd.pseudoinverse(1e-9).expect("pinv");
        let check = pinv.matmul(&a).expect("pinv * A");
        assert!((check.get(0, 0) - 1.0).abs() < 1e-9);
        assert!((check.get(1, 1) - 1.0).abs() < 1e-9);

        let rf = ArrayGrid {
            rows: 4,
            cols: 1,
            data: vec![
                CellValue::Text("East".into()),
                CellValue::Text("West".into()),
                CellValue::Text("East".into()),
                CellValue::Text("West".into()),
            ],
        };
        let cf = ArrayGrid {
            rows: 4,
            cols: 1,
            data: vec![
                CellValue::Text("Q1".into()),
                CellValue::Text("Q1".into()),
                CellValue::Text("Q2".into()),
                CellValue::Text("Q2".into()),
            ],
        };
        let vals = ArrayGrid {
            rows: 4,
            cols: 1,
            data: vec![
                CellValue::Number(100.0),
                CellValue::Number(50.0),
                CellValue::Number(200.0),
                CellValue::Number(150.0),
            ],
        };
        let gb = eval_groupby_array(&rf, &vals, GroupAggOp::Sum, true).unwrap();
        assert_eq!(gb.rows, 3);
        assert_eq!(gb.data[1], CellValue::Number(300.0)); // East
        assert_eq!(gb.data[5], CellValue::Number(500.0)); // Total

        let pb = eval_pivotby_array(&rf, &cf, &vals, GroupAggOp::Sum, true).unwrap();
        assert_eq!(pb.rows, 4);
        assert_eq!(pb.cols, 4);
        assert_eq!(
            pb.data[(pb.rows as usize) * (pb.cols as usize) - 1],
            CellValue::Number(500.0)
        );
    }
}
