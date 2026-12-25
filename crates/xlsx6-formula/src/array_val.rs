use crate::normalize_excel_f64;
use std::collections::HashMap;
use xlsx6_grid::{CalcError, CellValue, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

pub const MAX_ARRAY_CELL_BUDGET: usize = 1_048_576;
pub const MAX_CELL_TEXT_CHARS: usize = 32_767;

/// Contiguous row-major 2D value array (`idx = r * cols + c`) enabling cache-friendly dynamic array
/// spilling, broadcasting, `SEQUENCE`, `FILTER`, `SORT`, `UNIQUE`, `XLOOKUP`, and `MMULT`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArrayGrid {
    pub rows: u32,
    pub cols: u16,
    pub data: Vec<CellValue>,
}

impl ArrayGrid {
    pub fn new(rows: u32, cols: u16, data: Vec<CellValue>) -> Result<Self, CalcError> {
        if rows == 0 || cols == 0 || data.len() != (rows as usize) * (cols as usize) {
            return Err(CalcError::Calc);
        }
        Ok(Self { rows, cols, data })
    }

    pub fn filled(rows: u32, cols: u16, fill: CellValue) -> Result<Self, CalcError> {
        let len = (rows as usize)
            .checked_mul(cols as usize)
            .ok_or(CalcError::Num)?;
        if rows == 0 || cols == 0 || len > 2_000_000 {
            return Err(CalcError::Calc);
        }
        Ok(Self {
            rows,
            cols,
            data: vec![fill; len],
        })
    }

    #[inline]
    pub fn get(&self, r: u32, c: u16) -> &CellValue {
        &self.data[(r as usize) * (self.cols as usize) + (c as usize)]
    }

    #[inline]
    pub fn top_left(&self) -> CellValue {
        self.data.first().cloned().unwrap_or(CellValue::Blank)
    }

    pub fn try_transpose(&self) -> Result<Self, CalcError> {
        if self.rows > EXCEL_MAX_COLS as u32 || (self.cols as u32) > EXCEL_MAX_ROWS {
            return Err(CalcError::Value);
        }
        let mut out = Vec::with_capacity(self.data.len());
        for c in 0..self.cols {
            for r in 0..self.rows {
                out.push(self.get(r, c).clone());
            }
        }
        Ok(Self {
            rows: self.cols as u32,
            cols: self.rows as u16,
            data: out,
        })
    }

    pub fn transpose(&self) -> Self {
        self.try_transpose().unwrap_or_else(|e| Self {
            rows: 1,
            cols: 1,
            data: vec![CellValue::Error(e)],
        })
    }
}

pub fn fn_sequence(
    rows_f: f64,
    cols_f: f64,
    start: f64,
    step: f64,
) -> Result<ArrayGrid, CalcError> {
    if !rows_f.is_finite() || !cols_f.is_finite() || rows_f < 0.0 || cols_f < 0.0 {
        return Err(CalcError::Value);
    }
    if rows_f.trunc() > EXCEL_MAX_ROWS as f64 || cols_f.trunc() > EXCEL_MAX_COLS as f64 {
        return Err(CalcError::Num);
    }
    let rows = rows_f.trunc() as u32;
    let cols = cols_f.trunc() as u16;
    if rows == 0 || cols == 0 {
        return Err(CalcError::Calc);
    }
    let total = (rows as usize)
        .checked_mul(cols as usize)
        .ok_or(CalcError::Num)?;
    if total > 1_048_576 {
        return Err(CalcError::Num);
    }
    let mut data = Vec::with_capacity(total);
    for i in 0..total {
        data.push(CellValue::Number(normalize_excel_f64(
            start + (i as f64) * step,
        )));
    }
    ArrayGrid::new(rows, cols, data)
}

pub fn fn_vstack(grids: &[ArrayGrid]) -> Result<ArrayGrid, CalcError> {
    if grids.is_empty() {
        return Err(CalcError::Value);
    }
    let max_cols = grids.iter().map(|g| g.cols).max().unwrap_or(1);
    if max_cols > EXCEL_MAX_COLS {
        return Err(CalcError::Value);
    }
    let mut total_rows_u64 = 0u64;
    for g in grids {
        total_rows_u64 = total_rows_u64.saturating_add(g.rows as u64);
    }
    if total_rows_u64 == 0 || total_rows_u64 > EXCEL_MAX_ROWS as u64 {
        return Err(CalcError::Value);
    }
    let total_rows = total_rows_u64 as u32;
    let total_cells = (total_rows as usize)
        .checked_mul(max_cols as usize)
        .ok_or(CalcError::Num)?;
    if total_cells > MAX_ARRAY_CELL_BUDGET {
        return Err(CalcError::Num);
    }
    let mut data = Vec::with_capacity(total_cells);
    for g in grids {
        for r in 0..g.rows {
            for c in 0..max_cols {
                if c < g.cols {
                    data.push(g.get(r, c).clone());
                } else {
                    data.push(CellValue::Error(CalcError::NotAvailable));
                }
            }
        }
    }
    ArrayGrid::new(total_rows, max_cols, data)
}

pub fn fn_hstack(grids: &[ArrayGrid]) -> Result<ArrayGrid, CalcError> {
    if grids.is_empty() {
        return Err(CalcError::Value);
    }
    let max_rows = grids.iter().map(|g| g.rows).max().unwrap_or(1);
    if max_rows > EXCEL_MAX_ROWS {
        return Err(CalcError::Value);
    }
    let mut total_cols_u32 = 0u32;
    for g in grids {
        total_cols_u32 = total_cols_u32.saturating_add(g.cols as u32);
    }
    if total_cols_u32 == 0 || total_cols_u32 > EXCEL_MAX_COLS as u32 {
        return Err(CalcError::Value);
    }
    let total_cols = total_cols_u32 as u16;
    let total_cells = (max_rows as usize)
        .checked_mul(total_cols as usize)
        .ok_or(CalcError::Num)?;
    if total_cells > MAX_ARRAY_CELL_BUDGET {
        return Err(CalcError::Num);
    }
    let mut data = Vec::with_capacity(total_cells);
    for r in 0..max_rows {
        for g in grids {
            for c in 0..g.cols {
                if r < g.rows {
                    data.push(g.get(r, c).clone());
                } else {
                    data.push(CellValue::Error(CalcError::NotAvailable));
                }
            }
        }
    }
    ArrayGrid::new(max_rows, total_cols, data)
}

pub fn fn_tocol_torow(
    grid: &ArrayGrid,
    ignore: i32,
    scan_by_col: bool,
    as_row: bool,
) -> Result<ArrayGrid, CalcError> {
    let keep = |v: &CellValue| -> bool {
        match ignore {
            1 => !v.is_blank(),
            2 => !matches!(v, CellValue::Error(_)),
            3 => !v.is_blank() && !matches!(v, CellValue::Error(_)),
            _ => true,
        }
    };
    let mut items = Vec::with_capacity(grid.data.len());
    if scan_by_col {
        for c in 0..grid.cols {
            for r in 0..grid.rows {
                let v = grid.get(r, c);
                if keep(v) {
                    items.push(v.clone());
                }
            }
        }
    } else {
        for v in &grid.data {
            if keep(v) {
                items.push(v.clone());
            }
        }
    }
    if items.is_empty() {
        return Err(CalcError::Calc);
    }
    if items.len() > MAX_ARRAY_CELL_BUDGET {
        return Err(CalcError::Num);
    }
    if as_row {
        if items.len() > EXCEL_MAX_COLS as usize {
            return Err(CalcError::Value);
        }
        ArrayGrid::new(1, items.len() as u16, items)
    } else {
        if items.len() > EXCEL_MAX_ROWS as usize {
            return Err(CalcError::Value);
        }
        ArrayGrid::new(items.len() as u32, 1, items)
    }
}

pub fn fn_take_or_drop(
    grid: &ArrayGrid,
    row_param: Option<i32>,
    col_param: Option<i32>,
    is_drop: bool,
) -> Result<ArrayGrid, CalcError> {
    let r_len = grid.rows as i32;
    let c_len = grid.cols as i32;

    let (r_start, r_end) = slice_bounds(r_len, row_param, is_drop)?;
    let (c_start, c_end) = slice_bounds(c_len, col_param, is_drop)?;

    let out_r = (r_end - r_start) as u32;
    let out_c = (c_end - c_start) as u16;
    let mut data = Vec::with_capacity((out_r as usize) * (out_c as usize));
    for r in r_start..r_end {
        for c in c_start..c_end {
            data.push(grid.get(r as u32, c as u16).clone());
        }
    }
    ArrayGrid::new(out_r, out_c, data)
}

fn slice_bounds(len: i32, param: Option<i32>, is_drop: bool) -> Result<(i32, i32), CalcError> {
    let p = match param {
        Some(v) => v,
        None => return Ok((0, len)),
    };
    if p == 0 {
        return if is_drop {
            Ok((0, len))
        } else {
            Err(CalcError::Calc)
        };
    }
    if is_drop {
        if p.abs() >= len {
            return Err(CalcError::Calc);
        }
        if p > 0 {
            Ok((p, len))
        } else {
            Ok((0, len + p))
        }
    } else if p > 0 {
        Ok((0, p.min(len)))
    } else {
        Ok(((len + p).max(0), len))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum CanonicalCellKey {
    Blank,
    Num(u64),
    Text(String),
    Bool(bool),
    Err(CalcError),
}

fn canonical_row_key(row: &[CellValue]) -> Vec<CanonicalCellKey> {
    let mut out = Vec::with_capacity(row.len());
    for v in row {
        let k = match v {
            CellValue::Blank => CanonicalCellKey::Blank,
            CellValue::Number(n) => {
                let norm = normalize_excel_f64(*n);
                let clean = if norm == 0.0 { 0.0f64 } else { norm };
                CanonicalCellKey::Num(clean.to_bits())
            }
            CellValue::Text(s) => CanonicalCellKey::Text(s.to_lowercase()),
            CellValue::Bool(b) => CanonicalCellKey::Bool(*b),
            CellValue::Error(e) => CanonicalCellKey::Err(*e),
        };
        out.push(k);
    }
    out
}

pub fn fn_unique(
    grid: &ArrayGrid,
    by_col: bool,
    exactly_once: bool,
) -> Result<ArrayGrid, CalcError> {
    if !by_col {
        let mut rows_vec: Vec<Vec<CellValue>> = Vec::with_capacity(grid.rows as usize);
        let mut keys: Vec<Vec<CanonicalCellKey>> = Vec::with_capacity(grid.rows as usize);
        let mut counts: HashMap<Vec<CanonicalCellKey>, usize> =
            HashMap::with_capacity(grid.rows as usize);

        for r in 0..grid.rows {
            let mut row = Vec::with_capacity(grid.cols as usize);
            for c in 0..grid.cols {
                row.push(grid.get(r, c).clone());
            }
            let key = canonical_row_key(&row);
            *counts.entry(key.clone()).or_insert(0) += 1;
            keys.push(key);
            rows_vec.push(row);
        }

        let mut kept = Vec::new();
        if exactly_once {
            for (row, key) in rows_vec.into_iter().zip(keys) {
                if counts.get(&key).copied().unwrap_or(0) == 1 {
                    kept.push(row);
                }
            }
        } else {
            let mut seen = std::collections::HashSet::with_capacity(counts.len());
            for (row, key) in rows_vec.into_iter().zip(keys) {
                if seen.insert(key) {
                    kept.push(row);
                }
            }
        }
        if kept.is_empty() {
            return Err(CalcError::Calc);
        }
        let out_r = kept.len() as u32;
        let data: Vec<CellValue> = kept.into_iter().flatten().collect();
        ArrayGrid::new(out_r, grid.cols, data)
    } else {
        let tr = grid.try_transpose()?;
        let uniq_tr = fn_unique(&tr, false, exactly_once)?;
        uniq_tr.try_transpose()
    }
}

pub fn fn_mmult(a: &ArrayGrid, b: &ArrayGrid) -> Result<ArrayGrid, CalcError> {
    if (a.cols as u32) != b.rows {
        return Err(CalcError::Value);
    }
    let m = a.rows;
    let k = a.cols;
    let n = b.cols;
    let mut out = Vec::with_capacity((m as usize) * (n as usize));
    for i in 0..m {
        for j in 0..n {
            let mut sum = 0.0f64;
            for p in 0..k {
                let va = match a.get(i, p) {
                    CellValue::Number(x) => *x,
                    CellValue::Error(e) => return Err(*e),
                    _ => return Err(CalcError::Value),
                };
                let vb = match b.get(p as u32, j) {
                    CellValue::Number(x) => *x,
                    CellValue::Error(e) => return Err(*e),
                    _ => return Err(CalcError::Value),
                };
                sum += va * vb;
            }
            if !sum.is_finite() {
                return Err(CalcError::Num);
            }
            out.push(CellValue::Number(normalize_excel_f64(sum)));
        }
    }
    ArrayGrid::new(m, n, out)
}

pub fn fn_munit(dim_f: f64) -> Result<ArrayGrid, CalcError> {
    if !dim_f.is_finite() {
        return Err(CalcError::Value);
    }
    let n_i = dim_f.trunc() as i64;
    if !(1..=1400).contains(&n_i) {
        return Err(CalcError::Value);
    }
    let n = n_i as usize;
    let mut data = vec![CellValue::Number(0.0); n * n];
    for i in 0..n {
        data[i * n + i] = CellValue::Number(1.0);
    }
    ArrayGrid::new(n as u32, n as u16, data)
}

fn extract_square_matrix(grid: &ArrayGrid) -> Result<(usize, Vec<Vec<f64>>, f64), CalcError> {
    for v in &grid.data {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    if grid.rows == 0 || grid.cols == 0 || grid.rows != (grid.cols as u32) {
        return Err(CalcError::Value);
    }
    let n = grid.rows as usize;
    let mut mat = vec![vec![0.0f64; n]; n];
    let mut max_abs = 0.0f64;
    for (r, row) in mat.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            match grid.get(r as u32, c as u16) {
                CellValue::Number(x) if x.is_finite() => {
                    *cell = *x;
                    let ax = x.abs();
                    if ax > max_abs {
                        max_abs = ax;
                    }
                }
                _ => return Err(CalcError::Value),
            }
        }
    }
    Ok((n, mat, max_abs))
}

pub fn fn_mdeterm(grid: &ArrayGrid) -> Result<f64, CalcError> {
    let (n, mut lu, max_abs) = extract_square_matrix(grid)?;
    if max_abs == 0.0 {
        return Ok(0.0);
    }
    if n == 1 {
        return Ok(normalize_excel_f64(lu[0][0]));
    }
    let tol = 1e-15 * max_abs * (n as f64);
    let mut det_sign = 1.0f64;
    for k in 0..n {
        let mut piv_row = k;
        let mut piv_val = lu[k][k].abs();
        for (r, row) in lu.iter().enumerate().skip(k + 1) {
            let cand = row[k].abs();
            if cand > piv_val {
                piv_val = cand;
                piv_row = r;
            }
        }
        if piv_val <= tol {
            return Ok(0.0);
        }
        if piv_row != k {
            lu.swap(k, piv_row);
            det_sign = -det_sign;
        }
        let piv = lu[k][k];
        let (head, tail) = lu.split_at_mut(k + 1);
        let piv_slice = &head[k];
        for row in tail.iter_mut() {
            let factor = row[k] / piv;
            row[k] = factor;
            for (dst, &pv) in row[(k + 1)..].iter_mut().zip(&piv_slice[(k + 1)..]) {
                *dst -= factor * pv;
            }
        }
    }
    let mut det = det_sign;
    for (i, row) in lu.iter().enumerate() {
        det *= row[i];
    }
    if !det.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(det))
}

pub fn fn_minverse(grid: &ArrayGrid) -> Result<ArrayGrid, CalcError> {
    let (n, mut lu, max_abs) = extract_square_matrix(grid)?;
    if max_abs == 0.0 {
        return Err(CalcError::Num);
    }
    if n == 1 {
        if lu[0][0] == 0.0 {
            return Err(CalcError::Num);
        }
        let inv0 = 1.0 / lu[0][0];
        if !inv0.is_finite() {
            return Err(CalcError::Num);
        }
        return ArrayGrid::new(1, 1, vec![CellValue::Number(normalize_excel_f64(inv0))]);
    }
    let tol = 1e-15 * max_abs * (n as f64);
    let mut perm: Vec<usize> = (0..n).collect();
    for k in 0..n {
        let mut piv_row = k;
        let mut piv_val = lu[k][k].abs();
        for (r, row) in lu.iter().enumerate().skip(k + 1) {
            let cand = row[k].abs();
            if cand > piv_val {
                piv_val = cand;
                piv_row = r;
            }
        }
        if piv_val <= tol {
            return Err(CalcError::Num);
        }
        if piv_row != k {
            lu.swap(k, piv_row);
            perm.swap(k, piv_row);
        }
        let piv = lu[k][k];
        let (head, tail) = lu.split_at_mut(k + 1);
        let piv_slice = &head[k];
        for row in tail.iter_mut() {
            let factor = row[k] / piv;
            row[k] = factor;
            for (dst, &pv) in row[(k + 1)..].iter_mut().zip(&piv_slice[(k + 1)..]) {
                *dst -= factor * pv;
            }
        }
    }

    let mut inv_cols = vec![vec![0.0f64; n]; n];
    for (col, inv_col) in inv_cols.iter_mut().enumerate() {
        let mut y = vec![0.0f64; n];
        for i in 0..n {
            let mut sum = if perm[i] == col { 1.0 } else { 0.0 };
            for (j, &yj) in y.iter().enumerate().take(i) {
                sum -= lu[i][j] * yj;
            }
            y[i] = sum;
        }
        let mut x = vec![0.0f64; n];
        for i in (0..n).rev() {
            let mut sum = y[i];
            for (j, &xj) in x.iter().enumerate().skip(i + 1) {
                sum -= lu[i][j] * xj;
            }
            let xi = sum / lu[i][i];
            if !xi.is_finite() {
                return Err(CalcError::Num);
            }
            x[i] = xi;
        }
        *inv_col = x;
    }

    let mut out = Vec::with_capacity(n * n);
    for r in 0..n {
        for col_vec in &inv_cols {
            out.push(CellValue::Number(normalize_excel_f64(col_vec[r])));
        }
    }
    ArrayGrid::new(n as u32, n as u16, out)
}

pub fn fn_wraprows_wrapcols(
    grid: &ArrayGrid,
    wrap_f: f64,
    pad: CellValue,
    by_cols: bool,
) -> Result<ArrayGrid, CalcError> {
    if grid.rows != 1 && grid.cols != 1 {
        return Err(CalcError::Value);
    }
    if !wrap_f.is_finite() {
        return Err(CalcError::Num);
    }
    let w_i = wrap_f.trunc() as i64;
    if w_i < 1 {
        return Err(CalcError::Num);
    }
    let w = w_i as usize;
    let n = grid.data.len();
    if n == 0 {
        return Err(CalcError::Calc);
    }
    if by_cols {
        if n <= w {
            let mut data = Vec::with_capacity(n);
            for v in &grid.data {
                data.push(match v {
                    CellValue::Blank => CellValue::Number(0.0),
                    other => other.clone(),
                });
            }
            return ArrayGrid::new(n as u32, 1, data);
        }
        let cols = n.div_ceil(w);
        let rows = w;
        let mut data = vec![pad; rows * cols];
        for (idx, v) in grid.data.iter().enumerate() {
            let c = idx / rows;
            let r = idx % rows;
            data[r * cols + c] = match v {
                CellValue::Blank => CellValue::Number(0.0),
                other => other.clone(),
            };
        }
        ArrayGrid::new(rows as u32, cols as u16, data)
    } else {
        if n <= w {
            let mut data = Vec::with_capacity(n);
            for v in &grid.data {
                data.push(match v {
                    CellValue::Blank => CellValue::Number(0.0),
                    other => other.clone(),
                });
            }
            return ArrayGrid::new(1, n as u16, data);
        }
        let rows = n.div_ceil(w);
        let cols = w;
        let mut data = vec![pad; rows * cols];
        for (idx, v) in grid.data.iter().enumerate() {
            data[idx] = match v {
                CellValue::Blank => CellValue::Number(0.0),
                other => other.clone(),
            };
        }
        ArrayGrid::new(rows as u32, cols as u16, data)
    }
}

pub fn fn_choosecols_chooserows(
    grid: &ArrayGrid,
    indices: &[i32],
    by_cols: bool,
) -> Result<ArrayGrid, CalcError> {
    if indices.is_empty() {
        return Err(CalcError::Value);
    }
    if by_cols {
        let max_c = grid.cols as i32;
        let mut resolved = Vec::with_capacity(indices.len());
        for &raw in indices {
            if raw == 0 || raw.abs() > max_c {
                return Err(CalcError::Value);
            }
            let c = if raw > 0 { raw - 1 } else { max_c + raw } as u16;
            resolved.push(c);
        }
        let out_c = resolved.len() as u16;
        let mut data = Vec::with_capacity((grid.rows as usize) * (out_c as usize));
        for r in 0..grid.rows {
            for &c in &resolved {
                data.push(grid.get(r, c).clone());
            }
        }
        ArrayGrid::new(grid.rows, out_c, data)
    } else {
        let max_r = grid.rows as i32;
        let mut resolved = Vec::with_capacity(indices.len());
        for &raw in indices {
            if raw == 0 || raw.abs() > max_r {
                return Err(CalcError::Value);
            }
            let r = if raw > 0 { raw - 1 } else { max_r + raw } as u32;
            resolved.push(r);
        }
        let out_r = resolved.len() as u32;
        let mut data = Vec::with_capacity((out_r as usize) * (grid.cols as usize));
        for &r in &resolved {
            for c in 0..grid.cols {
                data.push(grid.get(r, c).clone());
            }
        }
        ArrayGrid::new(out_r, grid.cols, data)
    }
}

pub fn fn_expand(
    grid: &ArrayGrid,
    rows_opt: Option<i64>,
    cols_opt: Option<i64>,
    pad: CellValue,
) -> Result<ArrayGrid, CalcError> {
    let out_r = match rows_opt {
        Some(r) => {
            if r < (grid.rows as i64) {
                return Err(CalcError::Value);
            }
            r as u32
        }
        None => grid.rows,
    };
    let out_c = match cols_opt {
        Some(c) => {
            if c < (grid.cols as i64) || c > 16_384 {
                return Err(CalcError::Value);
            }
            c as u16
        }
        None => grid.cols,
    };
    let mut out = ArrayGrid::filled(out_r, out_c, pad)?;
    for r in 0..grid.rows {
        for c in 0..grid.cols {
            out.data[(r as usize) * (out_c as usize) + (c as usize)] = grid.get(r, c).clone();
        }
    }
    Ok(out)
}
