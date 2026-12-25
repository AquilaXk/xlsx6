use std::f64::consts::PI;

use xlsx6_grid::{CellAddr, CellRect, CellValue, SheetId, StoredCell};

use xlsx6_edit::{EngineError, IntoSheetSelector, WorkbookEngine};

/// Interpolation strategy for filling missing numeric cells in a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingCellInterpolationMode {
    LinearRowWise,
    LinearColWise,
    CatmullRomColWise,
    Bilinear2D,
}

/// Result of a QR matrix decomposition (`A = Q * R`).
#[derive(Debug, Clone, PartialEq)]
pub struct QrDecompositionResult {
    pub q: Vec<Vec<f64>>,
    pub r: Vec<Vec<f64>>,
}

/// Eigenvalues, eigenvectors, and explained variance ratios of a symmetric matrix.
#[derive(Debug, Clone, PartialEq)]
pub struct SymmetricEigenResult {
    pub eigenvalues: Vec<f64>,
    pub eigenvectors: Vec<Vec<f64>>,
    pub explained_variance_ratio: Vec<f64>,
    pub sweeps: usize,
}

/// Double-precision complex number used for radix-2 FFT computations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Complex64 {
    pub re: f64,
    pub im: f64,
}

impl Complex64 {
    /// Constructs a complex number from real and imaginary components.
    #[inline]
    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// Returns the Euclidean magnitude (`sqrt(re^2 + im^2)`).
    #[inline]
    pub fn magnitude(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Returns the phase angle in radians (`atan2(im, re)`).
    #[inline]
    pub fn phase_rad(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// Scales both real and imaginary components by `s`.
    #[inline]
    pub fn scale(self, s: f64) -> Self {
        Self {
            re: self.re * s,
            im: self.im * s,
        }
    }

    /// Formats the complex number in spreadsheet `COMPLEX`/`IM*` text notation.
    pub fn to_excel_im_text(self) -> String {
        let r = if self.re.abs() < 1e-13 { 0.0 } else { self.re };
        let im = if self.im.abs() < 1e-13 { 0.0 } else { self.im };
        if im == 0.0 {
            format!("{:.6}", r)
        } else if r == 0.0 {
            format!("{:.6}i", im)
        } else if im > 0.0 {
            format!("{:.6}+{:.6}i", r, im)
        } else {
            format!("{:.6}-{:.6}i", r, im.abs())
        }
    }
}

impl std::ops::Add for Complex64 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self {
            re: self.re + rhs.re,
            im: self.im + rhs.im,
        }
    }
}

impl std::ops::Sub for Complex64 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self {
            re: self.re - rhs.re,
            im: self.im - rhs.im,
        }
    }
}

impl std::ops::Mul for Complex64 {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: Self) -> Self {
        Self {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

/// Computes the Householder QR decomposition of a dense rectangular matrix.
pub fn householder_qr_decompose(a: &[Vec<f64>]) -> Result<QrDecompositionResult, EngineError> {
    let m = a.len();
    if m == 0 {
        return Err(EngineError::InvalidActionPayload(
            "QR decomposition requires a non-empty matrix".to_owned(),
        ));
    }
    let n = a[0].len();
    if n == 0 || a.iter().any(|row| row.len() != n) {
        return Err(EngineError::InvalidActionPayload(
            "QR decomposition requires rectangular matrix rows".to_owned(),
        ));
    }

    let mut r = a.to_vec();
    let mut q = vec![vec![0.0; m]; m];
    for (i, row) in q.iter_mut().enumerate() {
        row[i] = 1.0;
    }

    let k_steps = m.saturating_sub(1).min(n);
    for k in 0..k_steps {
        let mut norm_sq = 0.0;
        for row in &r[k..m] {
            norm_sq += row[k] * row[k];
        }
        let norm_x = norm_sq.sqrt();
        if norm_x < 1e-14 {
            continue;
        }

        let alpha = if r[k][k] >= 0.0 { -norm_x } else { norm_x };
        let mut v = vec![0.0; m - k];
        v[0] = r[k][k] - alpha;
        for (dst, row) in v[1..].iter_mut().zip(&r[(k + 1)..m]) {
            *dst = row[k];
        }
        let v_norm_sq: f64 = v.iter().map(|&vi| vi * vi).sum();
        if v_norm_sq < 1e-28 {
            continue;
        }

        for col in k..n {
            let mut dot = 0.0;
            for (&vi, row) in v.iter().zip(&r[k..m]) {
                dot += vi * row[col];
            }
            let scale = 2.0 * dot / v_norm_sq;
            for (&vi, row) in v.iter().zip(&mut r[k..m]) {
                row[col] -= scale * vi;
            }
        }

        for row in &mut q {
            let mut dot = 0.0;
            for (&qri, &vi) in row[k..m].iter().zip(&v) {
                dot += qri * vi;
            }
            let scale = 2.0 * dot / v_norm_sq;
            for (qri, &vi) in row[k..m].iter_mut().zip(&v) {
                *qri -= scale * vi;
            }
        }
    }

    for (i, row) in r.iter_mut().enumerate() {
        for cell in row.iter_mut().take(i.min(n)) {
            if cell.abs() < 1e-13 {
                *cell = 0.0;
            }
        }
    }

    Ok(QrDecompositionResult { q, r })
}

/// Computes the lower-triangular Cholesky factor `L` such that `A = L * L^T` for a symmetric positive-definite matrix.
pub fn cholesky_lower_decompose(a: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, EngineError> {
    let n = a.len();
    if n == 0 || a.iter().any(|r| r.len() != n) {
        return Err(EngineError::InvalidActionPayload(
            "Cholesky decomposition requires a non-empty square matrix".to_owned(),
        ));
    }
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            if (a[i][j] - a[j][i]).abs() > 1e-7 * (a[i][j].abs().max(1.0)) {
                return Err(EngineError::InvalidActionPayload(
                    "Cholesky decomposition requires a symmetric matrix".to_owned(),
                ));
            }
            let sum: f64 = l[i][..j].iter().zip(&l[j][..j]).map(|(&a, &b)| a * b).sum();
            if i == j {
                let diag = a[i][i] - sum;
                if diag <= 1e-14 {
                    return Err(EngineError::InvalidActionPayload(
                        "matrix is not positive-definite in Cholesky decomposition".to_owned(),
                    ));
                }
                l[i][j] = diag.sqrt();
            } else {
                l[i][j] = (a[i][j] - sum) / l[j][j];
            }
        }
    }
    Ok(l)
}

/// Computes eigenvalues and eigenvectors of a symmetric matrix using cyclic Jacobi rotations.
pub fn jacobi_symmetric_eigen(
    matrix: &[Vec<f64>],
    max_sweeps: usize,
    tol: f64,
) -> Result<SymmetricEigenResult, EngineError> {
    let n = matrix.len();
    if n == 0 || matrix.iter().any(|r| r.len() != n) {
        return Err(EngineError::InvalidActionPayload(
            "Jacobi eigensolver requires a non-empty square matrix".to_owned(),
        ));
    }
    for (i, row) in matrix.iter().enumerate() {
        for (j, &m_ij) in row.iter().enumerate().skip(i + 1) {
            if (m_ij - matrix[j][i]).abs() > 1e-7 * m_ij.abs().max(1.0) {
                return Err(EngineError::InvalidActionPayload(
                    "Jacobi eigensolver requires a symmetric matrix".to_owned(),
                ));
            }
        }
    }

    let mut a = matrix.to_vec();
    let mut v = vec![vec![0.0; n]; n];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }

    let limit = max_sweeps.max(30);
    let eps = tol.max(1e-13);
    let mut sweeps = 0usize;

    while sweeps < limit {
        let mut max_off = 0.0;
        for (p, row) in a.iter().enumerate() {
            for &val_raw in &row[(p + 1)..] {
                let val = val_raw.abs();
                if val > max_off {
                    max_off = val;
                }
            }
        }
        if max_off <= eps {
            break;
        }
        sweeps += 1;

        for p in 0..n {
            for q in (p + 1)..n {
                let apq = a[p][q];
                if apq.abs() <= eps {
                    continue;
                }
                let app = a[p][p];
                let aqq = a[q][q];
                let tau = (aqq - app) / (2.0 * apq);
                let t = if tau >= 0.0 {
                    1.0 / (tau + (1.0 + tau * tau).sqrt())
                } else {
                    -1.0 / (-tau + (1.0 + tau * tau).sqrt())
                };
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;

                a[p][p] = app - t * apq;
                a[q][q] = aqq + t * apq;
                a[p][q] = 0.0;
                a[q][p] = 0.0;

                let updates: Vec<(usize, f64, f64)> = a
                    .iter()
                    .enumerate()
                    .filter(|&(r, _)| r != p && r != q)
                    .map(|(r, row)| {
                        let arp = row[p];
                        let arq = row[q];
                        (r, c * arp - s * arq, s * arp + c * arq)
                    })
                    .collect();
                for (r, nrp, nrq) in updates {
                    a[r][p] = nrp;
                    a[p][r] = nrp;
                    a[r][q] = nrq;
                    a[q][r] = nrq;
                }

                for row in &mut v {
                    let vrp = row[p];
                    let vrq = row[q];
                    row[p] = c * vrp - s * vrq;
                    row[q] = s * vrp + c * vrq;
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| {
        a[j][j]
            .partial_cmp(&a[i][i])
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let eigenvalues: Vec<f64> = order.iter().map(|&idx| a[idx][idx]).collect();
    let mut eigenvectors = vec![vec![0.0; n]; n];
    for r in 0..n {
        for (new_c, &old_c) in order.iter().enumerate() {
            eigenvectors[r][new_c] = v[r][old_c];
        }
    }

    let pos_sum: f64 = eigenvalues.iter().map(|&ev| ev.max(0.0)).sum();
    let ratios: Vec<f64> = if pos_sum > 1e-15 {
        eigenvalues
            .iter()
            .map(|&ev| ev.max(0.0) / pos_sum)
            .collect()
    } else {
        vec![0.0; n]
    };

    Ok(SymmetricEigenResult {
        eigenvalues,
        eigenvectors,
        explained_variance_ratio: ratios,
        sweeps,
    })
}

/// Solves the linear system `A * X = B` using LU decomposition with partial pivoting.
pub fn lu_solve_linear_system(
    a: &[Vec<f64>],
    b: &[Vec<f64>],
) -> Result<Vec<Vec<f64>>, EngineError> {
    let n = a.len();
    if n == 0 || a.iter().any(|r| r.len() != n) || b.len() != n {
        return Err(EngineError::InvalidActionPayload(
            "LU linear solver requires n x n matrix A and n x k right-hand side B".to_owned(),
        ));
    }
    let rhs_cols = b.first().map(|r| r.len()).unwrap_or(0);
    if rhs_cols == 0 || b.iter().any(|r| r.len() != rhs_cols) {
        return Err(EngineError::InvalidActionPayload(
            "LU linear solver requires non-empty rectangular B".to_owned(),
        ));
    }

    let mut lu = a.to_vec();
    let mut perm: Vec<usize> = (0..n).collect();

    for k in 0..n {
        let mut piv = k;
        let mut max_v = lu[k][k].abs();
        for (i, row) in lu.iter().enumerate().skip(k + 1) {
            if row[k].abs() > max_v {
                max_v = row[k].abs();
                piv = i;
            }
        }
        if max_v < 1e-13 {
            return Err(EngineError::InvalidActionPayload(
                "singular matrix encountered in LU decomposition".to_owned(),
            ));
        }
        if piv != k {
            lu.swap(k, piv);
            perm.swap(k, piv);
        }
        let piv_diag = lu[k][k];
        let (head, tail) = lu.split_at_mut(k + 1);
        let piv_row = &head[k];
        for row in tail.iter_mut() {
            row[k] /= piv_diag;
            let mult = row[k];
            for (dst, &pv) in row[(k + 1)..].iter_mut().zip(&piv_row[(k + 1)..]) {
                *dst -= mult * pv;
            }
        }
    }

    let mut x = vec![vec![0.0; rhs_cols]; n];
    for col in 0..rhs_cols {
        let mut y = vec![0.0; n];
        for i in 0..n {
            let mut sum = b[perm[i]][col];
            for j in 0..i {
                sum -= lu[i][j] * y[j];
            }
            y[i] = sum;
        }
        for i in (0..n).rev() {
            let mut sum = y[i];
            for j in (i + 1)..n {
                sum -= lu[i][j] * x[j][col];
            }
            x[i][col] = sum / lu[i][i];
        }
    }
    Ok(x)
}

/// Computes a forward or inverse radix-2 Cooley-Tukey FFT on a power-of-two sample buffer.
pub fn radix2_cooley_tukey_fft(
    input: &[Complex64],
    inverse: bool,
) -> Result<Vec<Complex64>, EngineError> {
    let n = input.len();
    if n == 0 || (n & (n - 1)) != 0 {
        return Err(EngineError::InvalidActionPayload(
            "radix-2 FFT requires power-of-two sample length (1, 2, 4, ..., 4096)".to_owned(),
        ));
    }
    let mut buf = input.to_vec();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2usize;
    while len <= n {
        let ang = sign * 2.0 * PI / (len as f64);
        let wlen = Complex64::new(ang.cos(), ang.sin());
        let half = len / 2;
        let mut start = 0usize;
        while start < n {
            let mut w = Complex64::new(1.0, 0.0);
            for k in 0..half {
                let u = buf[start + k];
                let v = buf[start + k + half] * w;
                buf[start + k] = u + v;
                buf[start + k + half] = u - v;
                w = w * wlen;
            }
            start += len;
        }
        len <<= 1;
    }

    if inverse {
        let inv_n = 1.0 / (n as f64);
        for c in &mut buf {
            *c = c.scale(inv_n);
        }
    }
    Ok(buf)
}

fn catmull_rom_eval(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn interpolate_1d_series(seq: &[Option<f64>], cubic: bool) -> Vec<Option<f64>> {
    let known: Vec<(usize, f64)> = seq
        .iter()
        .enumerate()
        .filter_map(|(i, vo)| vo.map(|v| (i, v)))
        .collect();
    if known.len() < 2 {
        return seq.to_vec();
    }

    let mut out = seq.to_vec();
    for seg in 0..(known.len() - 1) {
        let (i1, y1) = known[seg];
        let (i2, y2) = known[seg + 1];
        if i2 <= i1 + 1 {
            continue;
        }
        let p0 = if seg > 0 {
            known[seg - 1].1
        } else {
            2.0 * y1 - y2
        };
        let p3 = if seg + 2 < known.len() {
            known[seg + 2].1
        } else {
            2.0 * y2 - y1
        };

        let span = (i2 - i1) as f64;
        for (offset, slot) in out[(i1 + 1)..i2].iter_mut().enumerate() {
            let t = ((offset + 1) as f64) / span;
            let val = if cubic {
                catmull_rom_eval(p0, y1, y2, p3, t)
            } else {
                y1 + t * (y2 - y1)
            };
            *slot = Some(val);
        }
    }
    out
}

fn extract_dense_f64_matrix(
    eng: &WorkbookEngine,
    sid: SheetId,
    rect: CellRect,
) -> Result<Vec<Vec<f64>>, EngineError> {
    let sh = &eng.sheets_slice()[sid.0 as usize];
    let rows = (rect.max_row - rect.min_row + 1) as usize;
    let cols = (rect.max_col - rect.min_col + 1) as usize;
    let mut mat = vec![vec![0.0; cols]; rows];
    for (r, row) in mat.iter_mut().enumerate() {
        for (c, slot) in row.iter_mut().enumerate() {
            let addr = CellAddr {
                row: rect.min_row + (r as u32),
                col: rect.min_col + (c as u16),
            };
            match sh.get_value(addr) {
                CellValue::Number(n) if n.is_finite() => *slot = n,
                CellValue::Blank => *slot = 0.0,
                _ => {
                    return Err(EngineError::InvalidActionPayload(format!(
                        "non-numeric matrix entry at {}",
                        addr.to_a1()
                    )))
                }
            }
        }
    }
    Ok(mat)
}

fn write_dense_f64_matrix_checked(
    eng: &mut WorkbookEngine,
    sid: SheetId,
    top_left: CellAddr,
    mat: &[Vec<f64>],
) -> Result<CellRect, EngineError> {
    let rows = mat.len();
    let cols = mat.first().map(|r| r.len()).unwrap_or(0);
    if rows == 0 || cols == 0 {
        return Ok(CellRect::single(top_left));
    }
    let rect = CellRect {
        min_row: top_left.row,
        min_col: top_left.col,
        max_row: top_left.row + (rows as u32) - 1,
        max_col: top_left.col + (cols as u16) - 1,
    };
    let _ = CellAddr::new(rect.max_row, rect.max_col)?;
    for r in rect.min_row..=rect.max_row {
        for c in rect.min_col..=rect.max_col {
            eng.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
        }
    }
    eng.run_checkpointed_edit(|eng| {
        for (ri, row_v) in mat.iter().enumerate() {
            for (ci, &val) in row_v.iter().enumerate() {
                let addr = CellAddr {
                    row: top_left.row + (ri as u32),
                    col: top_left.col + (ci as u16),
                };
                if let Some(sh) = eng.sheet_mut_by_id(sid) {
                    let st = sh.get(addr).map(|sc| sc.style).unwrap_or_default();
                    sh.set_cell(
                        addr,
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Number(val),
                            style: st,
                            is_spill_ghost: false,
                        },
                    );
                }
            }
        }
        eng.rebuild_all_formula_bindings_and_recalc();
        Ok(())
    })?;
    Ok(rect)
}

/// Multiplies two worksheet ranges as dense matrices and writes the product to a destination range.
pub fn matrix_multiply_ranges_to_sheet(
    eng: &mut WorkbookEngine,
    left_sheet: impl IntoSheetSelector,
    left_rect: CellRect,
    right_sheet: impl IntoSheetSelector,
    right_rect: CellRect,
    dest_sheet: impl IntoSheetSelector,
    dest_top_left: CellAddr,
) -> Result<CellRect, EngineError> {
    let l_sid = left_sheet.resolve_sheet(eng)?;
    let r_sid = right_sheet.resolve_sheet(eng)?;
    let d_sid = dest_sheet.resolve_sheet(eng)?;

    let a = extract_dense_f64_matrix(eng, l_sid, left_rect)?;
    let b = extract_dense_f64_matrix(eng, r_sid, right_rect)?;
    let m = a.len();
    let k = a[0].len();
    if b.len() != k {
        return Err(EngineError::InvalidActionPayload(
            "inner dimensions of A and B do not match for matrix multiplication".to_owned(),
        ));
    }
    let n = b[0].len();
    let mut prod = vec![vec![0.0; n]; m];
    for i in 0..m {
        for p in 0..k {
            let a_ip = a[i][p];
            if a_ip != 0.0 {
                for j in 0..n {
                    prod[i][j] += a_ip * b[p][j];
                }
            }
        }
    }
    write_dense_f64_matrix_checked(eng, d_sid, dest_top_left, &prod)
}

/// Solves `A * X = B` from two worksheet ranges and writes the solution matrix to a destination range.
pub fn matrix_lu_solve_to_sheet(
    eng: &mut WorkbookEngine,
    a_sheet: impl IntoSheetSelector,
    a_rect: CellRect,
    b_sheet: impl IntoSheetSelector,
    b_rect: CellRect,
    dest_sheet: impl IntoSheetSelector,
    dest_top_left: CellAddr,
) -> Result<CellRect, EngineError> {
    let a_sid = a_sheet.resolve_sheet(eng)?;
    let b_sid = b_sheet.resolve_sheet(eng)?;
    let d_sid = dest_sheet.resolve_sheet(eng)?;

    let a = extract_dense_f64_matrix(eng, a_sid, a_rect)?;
    let b = extract_dense_f64_matrix(eng, b_sid, b_rect)?;
    let x = lu_solve_linear_system(&a, &b)?;
    write_dense_f64_matrix_checked(eng, d_sid, dest_top_left, &x)
}

/// Performs Householder QR decomposition on a worksheet range and writes `Q` and `R` to destination ranges.
pub fn matrix_qr_decompose_to_sheet(
    eng: &mut WorkbookEngine,
    source_sheet: impl IntoSheetSelector,
    source_rect: CellRect,
    dest_sheet: impl IntoSheetSelector,
    q_top_left: CellAddr,
    r_top_left: CellAddr,
) -> Result<(CellRect, CellRect), EngineError> {
    let src_sid = source_sheet.resolve_sheet(eng)?;
    let dst_sid = dest_sheet.resolve_sheet(eng)?;
    let a = extract_dense_f64_matrix(eng, src_sid, source_rect)?;
    let qr = householder_qr_decompose(&a)?;
    let q_rect = write_dense_f64_matrix_checked(eng, dst_sid, q_top_left, &qr.q)?;
    let r_rect = write_dense_f64_matrix_checked(eng, dst_sid, r_top_left, &qr.r)?;
    Ok((q_rect, r_rect))
}

/// Computes the Cholesky lower-triangular factor of a worksheet range and writes it to a destination range.
pub fn matrix_cholesky_to_sheet(
    eng: &mut WorkbookEngine,
    source_sheet: impl IntoSheetSelector,
    source_rect: CellRect,
    dest_sheet: impl IntoSheetSelector,
    dest_top_left: CellAddr,
) -> Result<CellRect, EngineError> {
    let src_sid = source_sheet.resolve_sheet(eng)?;
    let dst_sid = dest_sheet.resolve_sheet(eng)?;
    let a = extract_dense_f64_matrix(eng, src_sid, source_rect)?;
    let l = cholesky_lower_decompose(&a)?;
    write_dense_f64_matrix_checked(eng, dst_sid, dest_top_left, &l)
}

/// Computes eigenvalues and eigenvectors of a symmetric worksheet range and writes the summary table to a sheet.
pub fn matrix_symmetric_eigen_to_sheet(
    eng: &mut WorkbookEngine,
    source_sheet: impl IntoSheetSelector,
    source_rect: CellRect,
    dest_sheet: impl IntoSheetSelector,
    dest_top_left: CellAddr,
) -> Result<(CellRect, SymmetricEigenResult), EngineError> {
    let src_sid = source_sheet.resolve_sheet(eng)?;
    let dst_sid = dest_sheet.resolve_sheet(eng)?;
    let a = extract_dense_f64_matrix(eng, src_sid, source_rect)?;
    let eig = jacobi_symmetric_eigen(&a, 60, 1e-12)?;

    let n = eig.eigenvalues.len();
    let mut table = vec![vec![0.0; n]; n + 2];
    table[0].copy_from_slice(&eig.eigenvalues);
    table[1].copy_from_slice(&eig.explained_variance_ratio);
    for (r, ev_row) in eig.eigenvectors.iter().enumerate() {
        table[2 + r].copy_from_slice(ev_row);
    }
    let written = write_dense_f64_matrix_checked(eng, dst_sid, dest_top_left, &table)?;
    Ok((written, eig))
}

/// Runs a radix-2 FFT on a worksheet column and writes real, imaginary, magnitude, and spreadsheet text outputs.
pub fn radix2_fft_column_to_sheet(
    eng: &mut WorkbookEngine,
    source_sheet: impl IntoSheetSelector,
    source_col_rect: CellRect,
    dest_sheet: impl IntoSheetSelector,
    dest_top_left: CellAddr,
    inverse: bool,
) -> Result<(CellRect, Vec<Complex64>), EngineError> {
    let src_sid = source_sheet.resolve_sheet(eng)?;
    let dst_sid = dest_sheet.resolve_sheet(eng)?;
    let n = (source_col_rect.max_row - source_col_rect.min_row + 1) as usize;

    let mut samples = Vec::with_capacity(n);
    for r in source_col_rect.min_row..=source_col_rect.max_row {
        let v = eng.sheets_slice()[src_sid.0 as usize].get_value(CellAddr {
            row: r,
            col: source_col_rect.min_col,
        });
        let c = match v {
            CellValue::Number(x) if x.is_finite() => Complex64::new(x, 0.0),
            CellValue::Blank => Complex64::new(0.0, 0.0),
            _ => {
                return Err(EngineError::InvalidActionPayload(
                    "FFT column input requires numeric samples".to_owned(),
                ))
            }
        };
        samples.push(c);
    }

    let spectrum = radix2_cooley_tukey_fft(&samples, inverse)?;
    let out_rect = CellRect {
        min_row: dest_top_left.row,
        min_col: dest_top_left.col,
        max_row: dest_top_left.row + (n as u32) - 1,
        max_col: dest_top_left.col + 3,
    };
    for r in out_rect.min_row..=out_rect.max_row {
        for c in out_rect.min_col..=out_rect.max_col {
            eng.verify_sheet_cell_write_allowed(dst_sid, CellAddr { row: r, col: c })?;
        }
    }

    let spec_clone = spectrum.clone();
    eng.run_checkpointed_edit(|eng| {
        if let Some(sh) = eng.sheet_mut_by_id(dst_sid) {
            for (i, z) in spec_clone.into_iter().enumerate() {
                let r = dest_top_left.row + (i as u32);
                let c0 = dest_top_left.col;
                sh.set_cell(
                    CellAddr { row: r, col: c0 },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Number(z.re),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
                sh.set_cell(
                    CellAddr {
                        row: r,
                        col: c0 + 1,
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Number(z.im),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
                sh.set_cell(
                    CellAddr {
                        row: r,
                        col: c0 + 2,
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Number(z.magnitude()),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
                sh.set_cell(
                    CellAddr {
                        row: r,
                        col: c0 + 3,
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(z.to_excel_im_text()),
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
        }
        eng.rebuild_all_formula_bindings_and_recalc();
        Ok(())
    })?;

    Ok((out_rect, spectrum))
}

/// Fills missing numeric cells within a worksheet range using the selected interpolation mode.
pub fn interpolate_missing_cells_in_range(
    eng: &mut WorkbookEngine,
    sheet: impl IntoSheetSelector,
    rect: CellRect,
    mode: MissingCellInterpolationMode,
) -> Result<usize, EngineError> {
    let sid = sheet.resolve_sheet(eng)?;
    for r in rect.min_row..=rect.max_row {
        for c in rect.min_col..=rect.max_col {
            eng.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
        }
    }

    let rows = (rect.max_row - rect.min_row + 1) as usize;
    let cols = (rect.max_col - rect.min_col + 1) as usize;
    let mut grid: Vec<Vec<Option<f64>>> = vec![vec![None; cols]; rows];

    for (ri, row) in grid.iter_mut().enumerate() {
        for (ci, slot) in row.iter_mut().enumerate() {
            let addr = CellAddr {
                row: rect.min_row + (ri as u32),
                col: rect.min_col + (ci as u16),
            };
            if let CellValue::Number(n) = eng.sheets_slice()[sid.0 as usize].get_value(addr) {
                if n.is_finite() {
                    *slot = Some(n);
                }
            }
        }
    }

    let filled_grid = match mode {
        MissingCellInterpolationMode::LinearRowWise => grid
            .iter()
            .map(|row| interpolate_1d_series(row, false))
            .collect(),
        MissingCellInterpolationMode::LinearColWise
        | MissingCellInterpolationMode::CatmullRomColWise => {
            let cubic = mode == MissingCellInterpolationMode::CatmullRomColWise;
            let mut next = grid.clone();
            for ci in 0..cols {
                let col_seq: Vec<Option<f64>> = (0..rows).map(|ri| grid[ri][ci]).collect();
                let interp = interpolate_1d_series(&col_seq, cubic);
                for ri in 0..rows {
                    next[ri][ci] = interp[ri];
                }
            }
            next
        }
        MissingCellInterpolationMode::Bilinear2D => {
            let row_pass: Vec<Vec<Option<f64>>> = grid
                .iter()
                .map(|row| interpolate_1d_series(row, false))
                .collect();
            let mut col_pass = row_pass.clone();
            for ci in 0..cols {
                let col_seq: Vec<Option<f64>> = (0..rows).map(|ri| row_pass[ri][ci]).collect();
                let interp = interpolate_1d_series(&col_seq, false);
                for ri in 0..rows {
                    col_pass[ri][ci] = interp[ri];
                }
            }
            col_pass
        }
    };

    eng.run_checkpointed_edit(|eng| {
        let mut filled_count = 0usize;
        if let Some(sh) = eng.sheet_mut_by_id(sid) {
            for ri in 0..rows {
                for ci in 0..cols {
                    if grid[ri][ci].is_none() {
                        if let Some(new_v) = filled_grid[ri][ci] {
                            let addr = CellAddr {
                                row: rect.min_row + (ri as u32),
                                col: rect.min_col + (ci as u16),
                            };
                            let st = sh.get(addr).map(|sc| sc.style).unwrap_or_default();
                            sh.set_cell(
                                addr,
                                StoredCell {
                                    raw_formula: None,
                                    value: CellValue::Number(new_v),
                                    style: st,
                                    is_spill_ghost: false,
                                },
                            );
                            filled_count += 1;
                        }
                    }
                }
            }
        }
        if filled_count > 0 {
            eng.rebuild_all_formula_bindings_and_recalc();
        }
        Ok(filled_count)
    })
}
