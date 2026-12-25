use super::distributions::*;
use super::*;

pub(super) struct OlsFit {
    slopes_user_order: Vec<f64>,
    se_slopes_user_order: Vec<f64>,
    intercept: f64,
    se_intercept: Option<f64>,
    r2: f64,
    se_y: Option<f64>,
    f_stat: Option<f64>,
    df: f64,
    ss_reg: f64,
    ss_resid: f64,
}

pub(super) type RegressionXy = (Vec<f64>, usize, Vec<Vec<f64>>, bool);

pub(super) fn extract_regression_xy(
    y_grid: &ArrayGrid,
    x_opt: Option<&ArrayGrid>,
) -> Result<RegressionXy, CalcError> {
    let mut ys = Vec::with_capacity((y_grid.rows as usize) * (y_grid.cols as usize));
    for v in &y_grid.data {
        match v {
            CellValue::Error(e) => return Err(*e),
            CellValue::Number(n) => ys.push(*n),
            _ => return Err(CalcError::Value),
        }
    }
    if ys.is_empty() {
        return Err(CalcError::Value);
    }
    let y_is_col = y_grid.rows >= (y_grid.cols as u32);
    let n_obs = ys.len();

    match x_opt {
        None => {
            let col: Vec<f64> = (1..=n_obs).map(|i| i as f64).collect();
            Ok((ys, n_obs, vec![col], y_is_col))
        }
        Some(xg) => {
            for v in &xg.data {
                match v {
                    CellValue::Error(e) => return Err(*e),
                    CellValue::Number(_) => {}
                    _ => return Err(CalcError::Value),
                }
            }
            let yr = y_grid.rows as usize;
            let yc = y_grid.cols as usize;
            let xr = xg.rows as usize;
            let xc = xg.cols as usize;
            if yr > 1 && yc == 1 {
                if xr != yr {
                    return Err(CalcError::Ref);
                }
                let mut cols = Vec::with_capacity(xc);
                for c in 0..xc {
                    let mut v = Vec::with_capacity(yr);
                    for r in 0..yr {
                        if let CellValue::Number(n) = xg.get(r as u32, c as u16) {
                            v.push(*n);
                        }
                    }
                    cols.push(v);
                }
                Ok((ys, yr, cols, true))
            } else if yr == 1 && yc > 1 {
                if xc != yc {
                    return Err(CalcError::Ref);
                }
                let mut cols = Vec::with_capacity(xr);
                for r in 0..xr {
                    let mut v = Vec::with_capacity(yc);
                    for c in 0..yc {
                        if let CellValue::Number(n) = xg.get(r as u32, c as u16) {
                            v.push(*n);
                        }
                    }
                    cols.push(v);
                }
                Ok((ys, yc, cols, false))
            } else if yr == 1 && yc == 1 {
                if xr != 1 || xc != 1 {
                    return Err(CalcError::Ref);
                }
                let x0 = match &xg.data[0] {
                    CellValue::Number(n) => *n,
                    _ => return Err(CalcError::Value),
                };
                Ok((ys, 1, vec![vec![x0]], true))
            } else {
                if xr != yr || xc != yc {
                    return Err(CalcError::Ref);
                }
                let mut col = Vec::with_capacity(n_obs);
                for v in &xg.data {
                    if let CellValue::Number(n) = v {
                        col.push(*n);
                    }
                }
                Ok((ys, n_obs, vec![col], true))
            }
        }
    }
}

pub(super) fn solve_ols(
    ys: &[f64],
    x_cols: &[Vec<f64>],
    has_const: bool,
) -> Result<OlsFit, CalcError> {
    let n = ys.len();
    let k = x_cols.len();
    if n == 0 || k == 0 {
        return Err(CalcError::Value);
    }

    let p_tot = k + if has_const { 1 } else { 0 };
    let mut mat = vec![vec![0.0f64; p_tot]; n];
    let mut shifts = vec![0.0f64; p_tot];
    let mut pre_norms = vec![0.0f64; p_tot];
    let mut non_const_col = vec![true; p_tot];

    if has_const {
        for row in &mut mat {
            row[0] = 1.0;
        }
        pre_norms[0] = (n as f64).sqrt();
        for j in 0..k {
            let col = &x_cols[j];
            let mut sq = 0.0f64;
            let mut c_min = f64::INFINITY;
            let mut c_max = f64::NEG_INFINITY;
            for &v in col {
                sq += v * v;
                if v < c_min {
                    c_min = v;
                }
                if v > c_max {
                    c_max = v;
                }
            }
            pre_norms[1 + j] = sq.sqrt();
            if c_max == c_min {
                non_const_col[1 + j] = false;
                for r in 0..n {
                    mat[r][1 + j] = col[r];
                }
            } else if (c_max - c_min) < 0.05 * col[0].abs() {
                shifts[1 + j] = col[0];
                for r in 0..n {
                    mat[r][1 + j] = col[r] - col[0];
                }
            } else {
                for r in 0..n {
                    mat[r][1 + j] = col[r];
                }
            }
        }
    } else {
        for j in 0..k {
            let col = &x_cols[j];
            let sq: f64 = col.iter().map(|v| v * v).sum();
            pre_norms[j] = sq.sqrt();
            if sq == 0.0 {
                non_const_col[j] = false;
            }
            for r in 0..n {
                mat[r][j] = col[r];
            }
        }
    }

    let mut rhs = ys.to_vec();
    let start = if has_const {
        let mut v: Vec<f64> = (0..n).map(|r| mat[r][0]).collect();
        let nv = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if nv > 0.0 {
            v[0] += if v[0] >= 0.0 { nv } else { -nv };
            let un = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if un > 0.0 {
                for x in v.iter_mut() {
                    *x /= un;
                }
                for c in 0..p_tot {
                    let dot: f64 = v.iter().zip(&mat).map(|(&vr, row)| vr * row[c]).sum();
                    for (row, &vr) in mat.iter_mut().zip(&v) {
                        row[c] -= 2.0 * vr * dot;
                    }
                }
                let rdot: f64 = (0..n).map(|r| v[r] * rhs[r]).sum();
                for r in 0..n {
                    rhs[r] -= 2.0 * v[r] * rdot;
                }
            }
        }
        1usize
    } else {
        0usize
    };

    let mut post_norms = vec![0.0f64; p_tot];
    for (j, pn) in post_norms.iter_mut().enumerate() {
        *pn = mat[start..n]
            .iter()
            .map(|row| row[j] * row[j])
            .sum::<f64>()
            .sqrt();
    }

    let mut perm: Vec<usize> = (0..p_tot).collect();
    let tol = 5.5e-7f64;
    let mut steps_used = 0usize;
    let max_steps = k.min(n.saturating_sub(start));

    for s in 0..max_steps {
        let row_k = start + s;
        let mut best = row_k;
        let mut best_rn = -1.0f64;
        for j in row_k..p_tot {
            let rn = mat[row_k..n]
                .iter()
                .map(|row| row[j] * row[j])
                .sum::<f64>()
                .sqrt();
            if rn > best_rn {
                best_rn = rn;
                best = j;
            }
        }
        let orig_j = perm[best];
        if best_rn < tol * post_norms[orig_j] {
            break;
        }
        if best != row_k {
            for row in &mut mat {
                row.swap(row_k, best);
            }
            perm.swap(row_k, best);
        }
        if non_const_col[orig_j] && best_rn > 0.0 {
            let mlen = n - row_k;
            let mut v: Vec<f64> = mat[row_k..n].iter().map(|row| row[row_k]).collect();
            let nv = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if nv > 0.0 {
                v[0] += if v[0] >= 0.0 { nv } else { -nv };
                let un = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                if un > 0.0 {
                    for x in v.iter_mut() {
                        *x /= un;
                    }
                    for c in row_k..p_tot {
                        let dot: f64 = v
                            .iter()
                            .zip(&mat[row_k..n])
                            .map(|(&vi, row)| vi * row[c])
                            .sum();
                        for (row, &vi) in mat[row_k..n].iter_mut().zip(&v) {
                            row[c] -= 2.0 * vi * dot;
                        }
                    }
                    let rdot: f64 = (0..mlen).map(|i| v[i] * rhs[row_k + i]).sum();
                    for i in 0..mlen {
                        rhs[row_k + i] -= 2.0 * v[i] * rdot;
                    }
                }
            }
        }
        steps_used += 1;
    }

    let tot_active = start + steps_used;
    let mut valid_diag = vec![false; tot_active];
    for i in 0..tot_active {
        let oj = perm[i];
        if non_const_col[oj] && mat[i][i].abs() > tol * post_norms[oj] && mat[i][i].abs() > 0.0 {
            valid_diag[i] = true;
        }
    }

    let mut beta_piv = vec![0.0f64; tot_active];
    for i in (0..tot_active).rev() {
        if valid_diag[i] {
            let mut s_val = rhs[i];
            for m in (i + 1)..tot_active {
                s_val -= mat[i][m] * beta_piv[m];
            }
            beta_piv[i] = s_val / mat[i][i];
        }
    }

    let mut coeffs_full = vec![0.0f64; p_tot];
    for i in 0..tot_active {
        coeffs_full[perm[i]] = beta_piv[i];
    }
    if has_const {
        for j in 1..p_tot {
            if shifts[j] != 0.0 {
                coeffs_full[0] -= shifts[j] * coeffs_full[j];
            }
        }
    }

    let ss_reg: f64 = (start..tot_active).map(|r| rhs[r] * rhs[r]).sum();
    let ss_resid: f64 = (tot_active..n).map(|r| rhs[r] * rhs[r]).sum();
    let ss_tot = ss_reg + ss_resid;
    let r2 = if ss_tot <= 0.0 {
        if ss_resid <= 1e-24 {
            1.0
        } else {
            0.0
        }
    } else {
        (ss_reg / ss_tot).clamp(0.0, 1.0)
    };

    let df = (n.saturating_sub(tot_active)) as f64;
    let mse = if df > 0.0 { Some(ss_resid / df) } else { None };
    let se_y = mse.map(|v| v.sqrt());

    let mut r_mat = vec![vec![0.0f64; tot_active]; tot_active];
    for r in 0..tot_active {
        for c in r..tot_active {
            r_mat[r][c] = mat[r][c];
        }
    }
    if has_const {
        let neg_sqrt_n = -(n as f64).sqrt();
        for c in 1..tot_active {
            let oj = perm[c];
            if shifts[oj] != 0.0 {
                r_mat[0][c] += neg_sqrt_n * shifts[oj];
            }
        }
    }

    let mut r_inv = vec![vec![0.0f64; tot_active]; tot_active];
    for i in (0..tot_active).rev() {
        if !valid_diag[i] {
            continue;
        }
        r_inv[i][i] = 1.0 / r_mat[i][i];
        for j in (i + 1)..tot_active {
            if !valid_diag[j] {
                continue;
            }
            let mut sum = 0.0f64;
            for l in (i + 1)..=j {
                if valid_diag[l] {
                    sum += r_mat[i][l] * r_inv[l][j];
                }
            }
            r_inv[i][j] = -sum / r_mat[i][i];
        }
    }

    let mut se_full = vec![0.0f64; p_tot];
    if let Some(s2) = mse {
        for i in 0..tot_active {
            if valid_diag[i] {
                let norm_sq: f64 = (i..tot_active).map(|j| r_inv[i][j] * r_inv[i][j]).sum();
                se_full[perm[i]] = (s2 * norm_sq).max(0.0).sqrt();
            }
        }
    }

    let intercept = if has_const { coeffs_full[0] } else { 0.0 };
    let se_intercept = if has_const {
        mse.map(|_| se_full[0])
    } else {
        None
    };
    let offset = if has_const { 1 } else { 0 };
    let slopes_user: Vec<f64> = (0..k).map(|j| coeffs_full[offset + j]).collect();
    let se_slopes_user: Vec<f64> = (0..k).map(|j| se_full[offset + j]).collect();

    let reg_df = steps_used;
    let f_stat = match mse {
        Some(s2) if s2 > 0.0 && reg_df > 0 => Some((ss_reg / (reg_df as f64)) / s2),
        Some(s2) if s2 > 0.0 && reg_df == 0 => Some(0.0),
        _ => None,
    };

    Ok(OlsFit {
        slopes_user_order: slopes_user,
        se_slopes_user_order: se_slopes_user,
        intercept,
        se_intercept,
        r2,
        se_y,
        f_stat,
        df,
        ss_reg,
        ss_resid,
    })
}

pub fn fn_linest_logest(
    y_grid: &ArrayGrid,
    x_opt: Option<&ArrayGrid>,
    has_const: bool,
    stats: bool,
    is_logest: bool,
) -> Result<ArrayGrid, CalcError> {
    let (mut ys, _n, x_cols, _y_is_col) = extract_regression_xy(y_grid, x_opt)?;
    if is_logest {
        for y in &mut ys {
            if *y <= 0.0 {
                return Err(CalcError::Num);
            }
            *y = y.ln();
        }
    }
    let fit = solve_ols(&ys, &x_cols, has_const)?;
    let k = x_cols.len();
    let out_cols = (k + 1) as u16;
    let out_rows = if stats { 5u32 } else { 1u32 };
    let mut data =
        vec![CellValue::Error(CalcError::NotAvailable); (out_rows as usize) * (out_cols as usize)];

    for (pos, j) in (0..k).rev().enumerate() {
        let v = if is_logest {
            fit.slopes_user_order[j].exp()
        } else {
            fit.slopes_user_order[j]
        };
        data[pos] = CellValue::Number(normalize_excel_f64(v));
    }
    let b_val = if has_const {
        if is_logest {
            fit.intercept.exp()
        } else {
            fit.intercept
        }
    } else if is_logest {
        1.0
    } else {
        0.0
    };
    data[k] = CellValue::Number(normalize_excel_f64(b_val));

    if stats {
        let row_stride = out_cols as usize;
        for (pos, j) in (0..k).rev().enumerate() {
            data[row_stride + pos] = match fit.se_y {
                Some(_) => CellValue::Number(normalize_excel_f64(fit.se_slopes_user_order[j])),
                None => CellValue::Error(CalcError::Num),
            };
        }
        data[row_stride + k] = if !has_const {
            CellValue::Error(CalcError::NotAvailable)
        } else {
            match fit.se_intercept {
                Some(se) => CellValue::Number(normalize_excel_f64(se)),
                None => CellValue::Error(CalcError::Num),
            }
        };

        data[2 * row_stride] = CellValue::Number(normalize_excel_f64(fit.r2));
        data[2 * row_stride + 1] = match fit.se_y {
            Some(sey) => CellValue::Number(normalize_excel_f64(sey)),
            None => CellValue::Error(CalcError::Num),
        };

        data[3 * row_stride] = match fit.f_stat {
            Some(f) if f.is_finite() => CellValue::Number(normalize_excel_f64(f)),
            _ => CellValue::Error(CalcError::Num),
        };
        data[3 * row_stride + 1] = CellValue::Number(fit.df);

        data[4 * row_stride] = CellValue::Number(normalize_excel_f64(fit.ss_reg));
        data[4 * row_stride + 1] = CellValue::Number(normalize_excel_f64(fit.ss_resid));
    }

    Ok(ArrayGrid {
        rows: out_rows,
        cols: out_cols,
        data,
    })
}

pub fn fn_trend_growth(
    y_grid: &ArrayGrid,
    x_opt: Option<&ArrayGrid>,
    new_x_opt: Option<&ArrayGrid>,
    has_const: bool,
    is_growth: bool,
) -> Result<ArrayGrid, CalcError> {
    let (mut ys, _n, x_cols, y_is_col) = extract_regression_xy(y_grid, x_opt)?;
    if is_growth {
        for y in &mut ys {
            if *y <= 0.0 {
                return Err(CalcError::Num);
            }
            *y = y.ln();
        }
    }
    let fit = solve_ols(&ys, &x_cols, has_const)?;
    let k = x_cols.len();

    match new_x_opt {
        None => {
            let m = x_cols[0].len();
            let mut out = Vec::with_capacity(m);
            for i in 0..m {
                let mut lin = if has_const { fit.intercept } else { 0.0 };
                for (&slope, col) in fit.slopes_user_order.iter().zip(&x_cols) {
                    lin += slope * col[i];
                }
                let val = if is_growth { lin.exp() } else { lin };
                if !val.is_finite() {
                    return Err(CalcError::Num);
                }
                out.push(CellValue::Number(normalize_excel_f64(val)));
            }
            Ok(ArrayGrid {
                rows: y_grid.rows,
                cols: y_grid.cols,
                data: out,
            })
        }
        Some(nx) => {
            for v in &nx.data {
                match v {
                    CellValue::Error(e) => return Err(*e),
                    CellValue::Number(_) => {}
                    _ => return Err(CalcError::Value),
                }
            }
            if k == 1 {
                let mut out = Vec::with_capacity(nx.data.len());
                for v in &nx.data {
                    let xv = match v {
                        CellValue::Number(n) => *n,
                        _ => return Err(CalcError::Value),
                    };
                    let lin = (if has_const { fit.intercept } else { 0.0 })
                        + fit.slopes_user_order[0] * xv;
                    let val = if is_growth { lin.exp() } else { lin };
                    if !val.is_finite() {
                        return Err(CalcError::Num);
                    }
                    out.push(CellValue::Number(normalize_excel_f64(val)));
                }
                Ok(ArrayGrid {
                    rows: nx.rows,
                    cols: nx.cols,
                    data: out,
                })
            } else if y_is_col {
                if (nx.cols as usize) != k {
                    return Err(CalcError::Ref);
                }
                let m = nx.rows;
                let mut out = Vec::with_capacity(m as usize);
                for r in 0..m {
                    let mut lin = if has_const { fit.intercept } else { 0.0 };
                    for (c, &slope) in fit.slopes_user_order.iter().enumerate().take(k) {
                        if let CellValue::Number(xv) = nx.get(r, c as u16) {
                            lin += slope * (*xv);
                        }
                    }
                    let val = if is_growth { lin.exp() } else { lin };
                    if !val.is_finite() {
                        return Err(CalcError::Num);
                    }
                    out.push(CellValue::Number(normalize_excel_f64(val)));
                }
                Ok(ArrayGrid {
                    rows: m,
                    cols: 1,
                    data: out,
                })
            } else {
                if (nx.rows as usize) != k {
                    return Err(CalcError::Ref);
                }
                let m = nx.cols;
                let mut out = Vec::with_capacity(m as usize);
                for c in 0..m {
                    let mut lin = if has_const { fit.intercept } else { 0.0 };
                    for (r, &slope) in fit.slopes_user_order.iter().enumerate().take(k) {
                        if let CellValue::Number(xv) = nx.get(r as u32, c) {
                            lin += slope * (*xv);
                        }
                    }
                    let val = if is_growth { lin.exp() } else { lin };
                    if !val.is_finite() {
                        return Err(CalcError::Num);
                    }
                    out.push(CellValue::Number(normalize_excel_f64(val)));
                }
                Ok(ArrayGrid {
                    rows: 1,
                    cols: m,
                    data: out,
                })
            }
        }
    }
}

pub fn fn_skew(nums: &[f64], population: bool) -> Result<f64, CalcError> {
    let n = nums.len();
    if n < 3 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mean = nums.iter().sum::<f64>() / nf;
    let m2: f64 = nums.iter().map(|&x| (x - mean) * (x - mean)).sum();
    if m2 <= 0.0 {
        return Err(CalcError::DivZero);
    }
    if population {
        let sd = (m2 / nf).sqrt();
        if sd == 0.0 {
            return Err(CalcError::DivZero);
        }
        let m3: f64 = nums.iter().map(|&x| ((x - mean) / sd).powi(3)).sum();
        Ok(normalize_excel_f64(m3 / nf))
    } else {
        let sd = (m2 / (nf - 1.0)).sqrt();
        if sd == 0.0 {
            return Err(CalcError::DivZero);
        }
        let m3: f64 = nums.iter().map(|&x| ((x - mean) / sd).powi(3)).sum();
        Ok(normalize_excel_f64(m3 * nf / ((nf - 1.0) * (nf - 2.0))))
    }
}

pub fn fn_kurt(nums: &[f64]) -> Result<f64, CalcError> {
    let n = nums.len();
    if n < 4 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mean = nums.iter().sum::<f64>() / nf;
    let m2: f64 = nums.iter().map(|&x| (x - mean) * (x - mean)).sum();
    if m2 <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let sd = (m2 / (nf - 1.0)).sqrt();
    if sd == 0.0 {
        return Err(CalcError::DivZero);
    }
    let m4: f64 = nums.iter().map(|&x| ((x - mean) / sd).powi(4)).sum();
    let t1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4;
    let t2 = (3.0 * (nf - 1.0) * (nf - 1.0)) / ((nf - 2.0) * (nf - 3.0));
    Ok(normalize_excel_f64(t1 - t2))
}

pub fn fn_mode_mult(nums: &[f64]) -> Result<ArrayGrid, CalcError> {
    let mut counts: Vec<(f64, usize)> = Vec::new();
    let mut max_cnt = 0usize;
    for &x in nums {
        if let Some(entry) = counts.iter_mut().find(|(v, _)| (*v - x).abs() <= 1e-12) {
            entry.1 += 1;
            if entry.1 > max_cnt {
                max_cnt = entry.1;
            }
        } else {
            counts.push((x, 1));
            if 1 > max_cnt {
                max_cnt = 1;
            }
        }
    }
    if max_cnt < 2 {
        return Err(CalcError::NotAvailable);
    }
    let modes: Vec<CellValue> = counts
        .into_iter()
        .filter(|(_, c)| *c == max_cnt)
        .map(|(v, _)| CellValue::Number(normalize_excel_f64(v)))
        .collect();
    ArrayGrid::new(modes.len() as u32, 1, modes)
}

pub fn fn_frequency(data: &[f64], bins: &[f64]) -> Result<ArrayGrid, CalcError> {
    if bins.is_empty() {
        return ArrayGrid::new(1, 1, vec![CellValue::Number(data.len() as f64)]);
    }
    let mut indexed_bins: Vec<(usize, f64)> = bins.iter().copied().enumerate().collect();
    indexed_bins.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut bin_counts = vec![0usize; bins.len() + 1];
    for &x in data {
        let mut placed = false;
        for &(orig_idx, b_val) in &indexed_bins {
            if x <= b_val {
                bin_counts[orig_idx] += 1;
                placed = true;
                break;
            }
        }
        if !placed {
            bin_counts[bins.len()] += 1;
        }
    }
    let out: Vec<CellValue> = bin_counts
        .into_iter()
        .map(|c| CellValue::Number(c as f64))
        .collect();
    ArrayGrid::new(out.len() as u32, 1, out)
}

pub fn fn_sumx_pair(gx: &ArrayGrid, gy: &ArrayGrid, kind: u8) -> Result<f64, CalcError> {
    for v in gx.data.iter().chain(gy.data.iter()) {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    if gx.data.len() != gy.data.len() {
        return Err(CalcError::NotAvailable);
    }
    let mut acc = 0.0f64;
    let mut pairs = 0usize;
    for (vx, vy) in gx.data.iter().zip(gy.data.iter()) {
        if let (CellValue::Number(x), CellValue::Number(y)) = (vx, vy) {
            let term = match kind {
                0 => x * x - y * y,
                1 => x * x + y * y,
                _ => (x - y) * (x - y),
            };
            acc += term;
            pairs += 1;
        }
    }
    if pairs == 0 {
        return Err(CalcError::DivZero);
    }
    if !acc.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(acc))
}

pub fn fn_seriessum(x: f64, n: f64, m: f64, coeffs: &[f64]) -> Result<f64, CalcError> {
    if !x.is_finite() || !n.is_finite() || !m.is_finite() || coeffs.is_empty() {
        return Err(CalcError::Value);
    }
    let mut acc = 0.0f64;
    for (i, &c) in coeffs.iter().enumerate() {
        let exp = n + (i as f64) * m;
        if x == 0.0 && exp <= 0.0 {
            return Err(CalcError::Num);
        }
        let p = x.powf(exp);
        if !p.is_finite() {
            return Err(CalcError::Num);
        }
        acc += c * p;
    }
    if !acc.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(acc))
}

pub(super) fn paired_numeric_xy(
    gy: &ArrayGrid,
    gx: &ArrayGrid,
) -> Result<(Vec<f64>, Vec<f64>), CalcError> {
    for v in gy.data.iter().chain(gx.data.iter()) {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    if gy.data.len() != gx.data.len() || gy.data.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    let mut ys = Vec::new();
    let mut xs = Vec::new();
    for (vy, vx) in gy.data.iter().zip(gx.data.iter()) {
        if let (CellValue::Number(y), CellValue::Number(x)) = (vy, vx) {
            ys.push(*y);
            xs.push(*x);
        }
    }
    Ok((ys, xs))
}

pub fn fn_pearson_correl(gy: &ArrayGrid, gx: &ArrayGrid) -> Result<f64, CalcError> {
    let (ys, xs) = paired_numeric_xy(gy, gx)?;
    let n = ys.len();
    if n < 2 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0f64;
    let mut syy = 0.0f64;
    let mut sxy = 0.0f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    if sxx <= 0.0 || syy <= 0.0 {
        return Err(CalcError::DivZero);
    }
    Ok(normalize_excel_f64(
        (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0),
    ))
}

pub fn fn_steyx(gy: &ArrayGrid, gx: &ArrayGrid) -> Result<f64, CalcError> {
    let (ys, xs) = paired_numeric_xy(gy, gx)?;
    let n = ys.len();
    if n < 3 {
        return Err(CalcError::DivZero);
    }
    let nf = n as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0f64;
    let mut syy = 0.0f64;
    let mut sxy = 0.0f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    if sxx <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let sse = (syy - (sxy * sxy) / sxx).max(0.0);
    Ok(normalize_excel_f64((sse / (nf - 2.0)).sqrt()))
}

pub fn fn_forecast(x0: f64, gy: &ArrayGrid, gx: &ArrayGrid) -> Result<f64, CalcError> {
    if !x0.is_finite() {
        return Err(CalcError::Value);
    }
    let (ys, xs) = paired_numeric_xy(gy, gx)?;
    let n = ys.len();
    if n == 0 {
        return Err(CalcError::NotAvailable);
    }
    let nf = n as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0f64;
    let mut sxy = 0.0f64;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        sxx += dx * dx;
        sxy += dx * (y - my);
    }
    if sxx <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let b = sxy / sxx;
    let a = my - b * mx;
    Ok(normalize_excel_f64(a + b * x0))
}

pub fn fn_f_test(a: &[f64], b: &[f64]) -> Result<f64, CalcError> {
    if a.len() < 2 || b.len() < 2 {
        return Err(CalcError::DivZero);
    }
    let n1 = a.len() as f64;
    let n2 = b.len() as f64;
    let m1 = a.iter().sum::<f64>() / n1;
    let m2 = b.iter().sum::<f64>() / n2;
    let v1 = a.iter().map(|&x| (x - m1) * (x - m1)).sum::<f64>() / (n1 - 1.0);
    let v2 = b.iter().map(|&x| (x - m2) * (x - m2)).sum::<f64>() / (n2 - 1.0);
    if v1 <= 0.0 || v2 <= 0.0 {
        return Err(CalcError::DivZero);
    }
    let p_lower = fn_f_dist(v1 / v2, n1 - 1.0, n2 - 1.0, true)?;
    let p = 2.0 * p_lower.min(1.0 - p_lower);
    Ok(normalize_excel_f64(p.clamp(0.0, 1.0)))
}

pub fn fn_t_test(
    g1: &ArrayGrid,
    g2: &ArrayGrid,
    tails_raw: f64,
    kind_raw: f64,
) -> Result<f64, CalcError> {
    let tails = tails_raw.trunc() as i32;
    let kind = kind_raw.trunc() as i32;
    if !matches!(tails, 1 | 2) || !matches!(kind, 1..=3) {
        return Err(CalcError::Num);
    }
    for v in g1.data.iter().chain(g2.data.iter()) {
        if let CellValue::Error(e) = v {
            return Err(*e);
        }
    }
    let (t_abs, df) = if kind == 1 {
        let (xs, ys) = paired_numeric_xy(g1, g2)?;
        let n = xs.len();
        if n < 2 {
            return Err(CalcError::DivZero);
        }
        let nf = n as f64;
        let diffs: Vec<f64> = xs.iter().zip(ys.iter()).map(|(a, b)| a - b).collect();
        let md = diffs.iter().sum::<f64>() / nf;
        let vd = diffs.iter().map(|&d| (d - md) * (d - md)).sum::<f64>() / (nf - 1.0);
        if vd <= 0.0 {
            return Err(CalcError::DivZero);
        }
        (md.abs() / (vd / nf).sqrt(), nf - 1.0)
    } else {
        let a: Vec<f64> = g1
            .data
            .iter()
            .filter_map(|v| {
                if let CellValue::Number(n) = v {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        let b: Vec<f64> = g2
            .data
            .iter()
            .filter_map(|v| {
                if let CellValue::Number(n) = v {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        if a.len() < 2 || b.len() < 2 {
            return Err(CalcError::DivZero);
        }
        let n1 = a.len() as f64;
        let n2 = b.len() as f64;
        let m1 = a.iter().sum::<f64>() / n1;
        let m2 = b.iter().sum::<f64>() / n2;
        let v1 = a.iter().map(|&x| (x - m1) * (x - m1)).sum::<f64>() / (n1 - 1.0);
        let v2 = b.iter().map(|&x| (x - m2) * (x - m2)).sum::<f64>() / (n2 - 1.0);
        if kind == 2 {
            let df_p = n1 + n2 - 2.0;
            let sp2 = ((n1 - 1.0) * v1 + (n2 - 1.0) * v2) / df_p;
            if sp2 <= 0.0 {
                return Err(CalcError::DivZero);
            }
            let se = (sp2 * (1.0 / n1 + 1.0 / n2)).sqrt();
            ((m1 - m2).abs() / se, df_p)
        } else {
            let s1 = v1 / n1;
            let s2 = v2 / n2;
            let sum_s = s1 + s2;
            if sum_s <= 0.0 {
                return Err(CalcError::DivZero);
            }
            let df_w = (sum_s * sum_s) / ((s1 * s1) / (n1 - 1.0) + (s2 * s2) / (n2 - 1.0));
            ((m1 - m2).abs() / sum_s.sqrt(), df_w)
        }
    };
    let u = df / (df + t_abs * t_abs);
    let p_two = betainc(u, 0.5 * df, 0.5)?;
    let p = if tails == 1 { 0.5 * p_two } else { p_two };
    Ok(normalize_excel_f64(p))
}

pub fn fn_z_test(nums: &[f64], x: f64, sigma_opt: Option<f64>) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::NotAvailable);
    }
    let nf = nums.len() as f64;
    let mean = nums.iter().sum::<f64>() / nf;
    let sigma = match sigma_opt {
        Some(s) => {
            if s <= 0.0 {
                return Err(CalcError::Num);
            }
            s
        }
        None => {
            if nums.len() < 2 {
                return Err(CalcError::DivZero);
            }
            let var = nums.iter().map(|&v| (v - mean) * (v - mean)).sum::<f64>() / (nf - 1.0);
            if var <= 0.0 {
                return Err(CalcError::DivZero);
            }
            var.sqrt()
        }
    };
    let z = (mean - x) / (sigma / nf.sqrt());
    let p = 1.0 - norm_s_cdf(z);
    Ok(normalize_excel_f64(p))
}
