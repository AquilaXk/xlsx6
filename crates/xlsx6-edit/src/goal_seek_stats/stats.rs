use std::collections::BTreeMap;

use xlsx6_grid::{col_to_letters, CellAddr, CellRect, CellValue};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

use super::{
    gauss_jordan_invert, AnovaSingleFactorReport, DescriptiveStatsReport, OlsRegressionReport,
    SelectionQuickStats,
};

type CovStdMatrix = (Vec<String>, Vec<Vec<f64>>, Vec<f64>);

fn quantile_sorted(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    if sorted.len() == 1 {
        return Some(sorted[0]);
    }
    let pos = q.clamp(0.0, 1.0) * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - (lo as f64);
    Some(sorted[lo] * (1.0 - frac) + sorted[hi] * frac)
}

impl WorkbookEngine {
    /// Computes status-bar summary statistics (counts, sum, average, min, max) over `rect`.
    pub fn compute_selection_quick_stats(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        visible_only: bool,
    ) -> Result<SelectionQuickStats, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];

        let mut stats = SelectionQuickStats::default();
        let mut nums: Vec<f64> = Vec::new();

        for r in rect.min_row..=rect.max_row {
            if visible_only && sh.is_row_hidden(r) {
                continue;
            }
            for c in rect.min_col..=rect.max_col {
                if visible_only
                    && sh.col_widths.iter().any(|cw| {
                        c >= cw.min_col && c <= cw.max_col && (cw.hidden || cw.width <= 0.0)
                    })
                {
                    continue;
                }
                match sh.get_value(CellAddr { row: r, col: c }) {
                    CellValue::Blank => {}
                    CellValue::Number(n) if n.is_finite() => {
                        stats.non_blank_count += 1;
                        stats.numeric_count += 1;
                        stats.sum += n;
                        nums.push(n);
                    }
                    CellValue::Number(_) => {
                        stats.non_blank_count += 1;
                        stats.error_count += 1;
                    }
                    CellValue::Text(_) => {
                        stats.non_blank_count += 1;
                        stats.text_count += 1;
                    }
                    CellValue::Bool(_) => {
                        stats.non_blank_count += 1;
                    }
                    CellValue::Error(_) => {
                        stats.non_blank_count += 1;
                        stats.error_count += 1;
                    }
                }
            }
        }

        if !nums.is_empty() {
            nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mean = stats.sum / (nums.len() as f64);
            let var_p: f64 =
                nums.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / (nums.len() as f64);
            let p25 = quantile_sorted(&nums, 0.25);
            let p75 = quantile_sorted(&nums, 0.75);

            stats.average = Some(mean);
            stats.min = nums.first().copied();
            stats.max = nums.last().copied();
            stats.median = quantile_sorted(&nums, 0.50);
            stats.p25 = p25;
            stats.p75 = p75;
            stats.iqr = match (p25, p75) {
                (Some(q1), Some(q3)) => Some(q3 - q1),
                _ => None,
            };
            stats.variance_pop = Some(var_p);
            stats.stddev_pop = Some(var_p.sqrt());
        }

        Ok(stats)
    }

    /// Computes descriptive statistics (mean, median, mode, variance, skewness, kurtosis) for numeric cells in `rect`.
    pub fn compute_descriptive_statistics(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
    ) -> Result<DescriptiveStatsReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let mut nums = Vec::new();
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                if let CellValue::Number(n) = sh.get_value(CellAddr { row: r, col: c }) {
                    if n.is_finite() {
                        nums.push(n);
                    }
                }
            }
        }
        let n = nums.len();
        if n < 2 {
            return Err(EngineError::InvalidActionPayload(
                "descriptive statistics requires at least 2 numeric values".to_owned(),
            ));
        }
        nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let sum: f64 = nums.iter().sum();
        let nf = n as f64;
        let mean = sum / nf;
        let m2: f64 = nums.iter().map(|&x| (x - mean).powi(2)).sum();
        let var_s = m2 / (nf - 1.0);
        let std_s = var_s.sqrt();
        let se = std_s / nf.sqrt();
        let median = quantile_sorted(&nums, 0.5).unwrap_or(mean);

        let mut freq: BTreeMap<u64, (usize, f64)> = BTreeMap::new();
        for &v in &nums {
            let entry = freq.entry((v + 0.0).to_bits()).or_insert((0, v));
            entry.0 += 1;
        }
        let mode = freq
            .values()
            .filter(|&&(cnt, _)| cnt >= 2)
            .max_by_key(|&&(cnt, _)| cnt)
            .map(|&(_, val)| val);

        let skewness = if n >= 3 && std_s > 1e-15 {
            let m3_norm: f64 = nums.iter().map(|&x| ((x - mean) / std_s).powi(3)).sum();
            Some((nf / ((nf - 1.0) * (nf - 2.0))) * m3_norm)
        } else {
            None
        };

        let kurtosis = if n >= 4 && std_s > 1e-15 {
            let m4_norm: f64 = nums.iter().map(|&x| ((x - mean) / std_s).powi(4)).sum();
            let term1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4_norm;
            let term2 = (3.0 * (nf - 1.0).powi(2)) / ((nf - 2.0) * (nf - 3.0));
            Some(term1 - term2)
        } else {
            None
        };

        let min_v = nums[0];
        let max_v = nums[n - 1];
        Ok(DescriptiveStatsReport {
            count: n,
            mean,
            standard_error: se,
            median,
            mode,
            std_dev_sample: std_s,
            variance_sample: var_s,
            kurtosis,
            skewness,
            range: max_v - min_v,
            minimum: min_v,
            maximum: max_v,
            sum,
        })
    }

    /// Computes the pairwise Pearson correlation matrix across columns in `rect`.
    pub fn compute_correlation_matrix(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
    ) -> Result<(Vec<String>, Vec<Vec<f64>>), EngineError> {
        let (labels, cov, stds) =
            self.compute_cov_and_stds_internal(sheet, rect, has_headers, false)?;
        let k = labels.len();
        let mut corr = vec![vec![0.0; k]; k];
        for i in 0..k {
            corr[i][i] = 1.0;
            for j in (i + 1)..k {
                let denom = stds[i] * stds[j];
                let r = if denom > 1e-15 {
                    (cov[i][j] / denom).clamp(-1.0, 1.0)
                } else {
                    f64::NAN
                };
                corr[i][j] = r;
                corr[j][i] = r;
            }
        }
        Ok((labels, corr))
    }

    /// Computes the sample or population covariance matrix across columns in `rect`.
    pub fn compute_covariance_matrix(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
        sample_covariance: bool,
    ) -> Result<(Vec<String>, Vec<Vec<f64>>), EngineError> {
        let (labels, cov, _) =
            self.compute_cov_and_stds_internal(sheet, rect, has_headers, sample_covariance)?;
        Ok((labels, cov))
    }

    fn compute_cov_and_stds_internal(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
        sample: bool,
    ) -> Result<CovStdMatrix, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let cols = (rect.max_col - rect.min_col + 1) as usize;
        let start_row = if has_headers {
            rect.min_row + 1
        } else {
            rect.min_row
        };
        if start_row > rect.max_row {
            return Err(EngineError::InvalidActionPayload(
                "matrix range contains no data rows".to_owned(),
            ));
        }

        let mut labels = Vec::with_capacity(cols);
        for off in 0..cols {
            let c = rect.min_col + (off as u16);
            if has_headers {
                if let CellValue::Text(s) = sh.get_value(CellAddr {
                    row: rect.min_row,
                    col: c,
                }) {
                    labels.push(s);
                    continue;
                }
            }
            labels.push(format!("Column {}", col_to_letters(c)));
        }

        let mut col_series: Vec<Vec<f64>> = vec![Vec::new(); cols];
        for r in start_row..=rect.max_row {
            let mut row_nums = Vec::with_capacity(cols);
            let mut all_valid = true;
            for off in 0..cols {
                match sh.get_value(CellAddr {
                    row: r,
                    col: rect.min_col + (off as u16),
                }) {
                    CellValue::Number(v) if v.is_finite() => row_nums.push(v),
                    _ => {
                        all_valid = false;
                        break;
                    }
                }
            }
            if all_valid {
                for (off, v) in row_nums.into_iter().enumerate() {
                    col_series[off].push(v);
                }
            }
        }

        let n = col_series.first().map(|s| s.len()).unwrap_or(0);
        if n < 2 {
            return Err(EngineError::InvalidActionPayload(
                "correlation/covariance requires at least 2 complete numeric rows".to_owned(),
            ));
        }
        let denom = if sample { (n - 1) as f64 } else { n as f64 };
        let means: Vec<f64> = col_series
            .iter()
            .map(|s| s.iter().sum::<f64>() / (n as f64))
            .collect();

        let mut cov = vec![vec![0.0; cols]; cols];
        let mut stds = vec![0.0; cols];
        for i in 0..cols {
            for j in i..cols {
                let c_ij: f64 = (0..n)
                    .map(|t| (col_series[i][t] - means[i]) * (col_series[j][t] - means[j]))
                    .sum::<f64>()
                    / denom;
                cov[i][j] = c_ij;
                cov[j][i] = c_ij;
            }
            stds[i] = cov[i][i].max(0.0).sqrt();
        }
        Ok((labels, cov, stds))
    }

    /// Fits an Ordinary Least Squares (OLS) multiple linear regression of `y_col_rect` on `x_rect`.
    pub fn compute_ols_multiple_regression(
        &self,
        sheet: impl IntoSheetSelector,
        y_col_rect: CellRect,
        x_rect: CellRect,
        include_intercept: bool,
    ) -> Result<OlsRegressionReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];
        let n_rows = (y_col_rect.max_row - y_col_rect.min_row + 1) as usize;
        let x_rows = (x_rect.max_row - x_rect.min_row + 1) as usize;
        if n_rows != x_rows || y_col_rect.min_col != y_col_rect.max_col {
            return Err(EngineError::InvalidActionPayload(
                "OLS regression requires a 1-column Y range with identical row count to X range"
                    .to_owned(),
            ));
        }

        let p_raw = (x_rect.max_col - x_rect.min_col + 1) as usize;
        let k = p_raw + usize::from(include_intercept);
        if n_rows <= k {
            return Err(EngineError::InvalidActionPayload(
                "OLS regression requires more observations than parameters".to_owned(),
            ));
        }

        let mut y_vec = Vec::with_capacity(n_rows);
        let mut x_mat = Vec::with_capacity(n_rows);

        for offset in 0..n_rows {
            let yv = match sh.get_value(CellAddr {
                row: y_col_rect.min_row + (offset as u32),
                col: y_col_rect.min_col,
            }) {
                CellValue::Number(n) if n.is_finite() => n,
                _ => {
                    return Err(EngineError::InvalidActionPayload(
                        "non-numeric observation in Y range".to_owned(),
                    ))
                }
            };
            let mut row_x = Vec::with_capacity(k);
            if include_intercept {
                row_x.push(1.0);
            }
            for c_off in 0..p_raw {
                let xv = match sh.get_value(CellAddr {
                    row: x_rect.min_row + (offset as u32),
                    col: x_rect.min_col + (c_off as u16),
                }) {
                    CellValue::Number(n) if n.is_finite() => n,
                    _ => {
                        return Err(EngineError::InvalidActionPayload(
                            "non-numeric observation in X range".to_owned(),
                        ))
                    }
                };
                row_x.push(xv);
            }
            y_vec.push(yv);
            x_mat.push(row_x);
        }

        let mut xtx = vec![vec![0.0; k]; k];
        let mut xty = vec![0.0; k];
        for t in 0..n_rows {
            for i in 0..k {
                xty[i] += x_mat[t][i] * y_vec[t];
                for j in 0..k {
                    xtx[i][j] += x_mat[t][i] * x_mat[t][j];
                }
            }
        }

        let xtx_inv = gauss_jordan_invert(&xtx).ok_or_else(|| {
            EngineError::InvalidActionPayload(
                "singular design matrix X'X in multiple linear regression".to_owned(),
            )
        })?;

        let mut beta = vec![0.0; k];
        for i in 0..k {
            beta[i] = (0..k).map(|j| xtx_inv[i][j] * xty[j]).sum();
        }

        let y_mean = y_vec.iter().sum::<f64>() / (n_rows as f64);
        let mut ss_res = 0.0;
        let mut ss_tot = 0.0;
        let mut predicted_y = Vec::with_capacity(n_rows);
        let mut residuals = Vec::with_capacity(n_rows);

        for t in 0..n_rows {
            let y_hat: f64 = (0..k).map(|j| x_mat[t][j] * beta[j]).sum();
            let err = y_vec[t] - y_hat;
            ss_res += err * err;
            if include_intercept {
                ss_tot += (y_vec[t] - y_mean).powi(2);
            } else {
                ss_tot += y_vec[t].powi(2);
            }
            predicted_y.push(y_hat);
            residuals.push(err);
        }

        let df_res = (n_rows - k) as f64;
        let df_tot = if include_intercept {
            (n_rows - 1) as f64
        } else {
            n_rows as f64
        };
        let mse = ss_res / df_res;
        let std_error = mse.sqrt();

        let r_sq = if ss_tot > 1e-15 {
            (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let adj_r_sq = 1.0 - (1.0 - r_sq) * (df_tot / df_res);
        let ss_reg = (ss_tot - ss_res).max(0.0);
        let df_reg = (p_raw.max(1)) as f64;
        let f_stat = if mse > 1e-15 {
            (ss_reg / df_reg) / mse
        } else {
            f64::INFINITY
        };

        let mut std_errors = vec![0.0; k];
        let mut t_stats = vec![0.0; k];
        for j in 0..k {
            let se_j = (mse * xtx_inv[j][j].max(0.0)).sqrt();
            std_errors[j] = se_j;
            t_stats[j] = if se_j > 1e-15 { beta[j] / se_j } else { 0.0 };
        }

        Ok(OlsRegressionReport {
            observations: n_rows,
            predictors: p_raw,
            r_squared: r_sq,
            adjusted_r_squared: adj_r_sq,
            standard_error: std_error,
            f_statistic: f_stat,
            coefficients: beta,
            std_errors,
            t_statistics: t_stats,
            predicted_y,
            residuals,
        })
    }

    /// Runs a single-factor (one-way) ANOVA F-test across row or column groups in `rect`.
    pub fn compute_anova_single_factor(
        &self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        grouped_by_columns: bool,
        has_labels: bool,
    ) -> Result<AnovaSingleFactorReport, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let sh = &self.sheets[sid.0 as usize];

        let mut groups: Vec<Vec<f64>> = Vec::new();
        if grouped_by_columns {
            let r0 = if has_labels {
                rect.min_row + 1
            } else {
                rect.min_row
            };
            for c in rect.min_col..=rect.max_col {
                let mut g = Vec::new();
                for r in r0..=rect.max_row {
                    if let CellValue::Number(v) = sh.get_value(CellAddr { row: r, col: c }) {
                        if v.is_finite() {
                            g.push(v);
                        }
                    }
                }
                if !g.is_empty() {
                    groups.push(g);
                }
            }
        } else {
            let c0 = if has_labels {
                rect.min_col + 1
            } else {
                rect.min_col
            };
            for r in rect.min_row..=rect.max_row {
                let mut g = Vec::new();
                for c in c0..=rect.max_col {
                    if let CellValue::Number(v) = sh.get_value(CellAddr { row: r, col: c }) {
                        if v.is_finite() {
                            g.push(v);
                        }
                    }
                }
                if !g.is_empty() {
                    groups.push(g);
                }
            }
        }

        let k = groups.len();
        let total_n: usize = groups.iter().map(|g| g.len()).sum();
        if k < 2 || total_n <= k {
            return Err(EngineError::InvalidActionPayload(
                "single-factor ANOVA requires >= 2 groups and N > k observations".to_owned(),
            ));
        }

        let grand_mean: f64 = groups.iter().flat_map(|g| g.iter()).sum::<f64>() / (total_n as f64);

        let mut group_means = Vec::with_capacity(k);
        let mut group_vars = Vec::with_capacity(k);
        let mut ss_between = 0.0;
        let mut ss_within = 0.0;

        for g in &groups {
            let ni = g.len() as f64;
            let mi = g.iter().sum::<f64>() / ni;
            let ssi: f64 = g.iter().map(|&x| (x - mi).powi(2)).sum();
            let vi = if g.len() > 1 { ssi / (ni - 1.0) } else { 0.0 };
            ss_between += ni * (mi - grand_mean).powi(2);
            ss_within += ssi;
            group_means.push(mi);
            group_vars.push(vi);
        }

        let df_between = k - 1;
        let df_within = total_n - k;
        let ms_between = ss_between / (df_between as f64);
        let ms_within = ss_within / (df_within as f64);
        let f_stat = if ms_within > 1e-15 {
            ms_between / ms_within
        } else {
            f64::INFINITY
        };

        Ok(AnovaSingleFactorReport {
            groups_count: k,
            total_observations: total_n,
            group_means,
            group_variances: group_vars,
            ss_between,
            df_between,
            ms_between,
            ss_within,
            df_within,
            ms_within,
            f_statistic: f_stat,
        })
    }
}

/// Computes a trailing simple moving average over `series` with window length `window`.
pub fn compute_moving_average(series: &[f64], window: usize) -> Vec<Option<f64>> {
    if window == 0 {
        return vec![None; series.len()];
    }
    let mut out = Vec::with_capacity(series.len());
    let mut running_sum = 0.0;
    for i in 0..series.len() {
        running_sum += series[i];
        if i >= window {
            running_sum -= series[i - window];
        }
        if i + 1 >= window {
            out.push(Some(running_sum / (window as f64)));
        } else {
            out.push(None);
        }
    }
    out
}

/// Computes single exponential smoothing over `series` using ECMA-376's `damping_factor` (`1 - alpha`).
pub fn compute_exponential_smoothing(series: &[f64], damping_factor: f64) -> Vec<f64> {
    if series.is_empty() {
        return Vec::new();
    }
    let damp = damping_factor.clamp(0.0, 1.0);
    let alpha = 1.0 - damp;
    let mut out = Vec::with_capacity(series.len());
    out.push(series[0]);
    for i in 1..series.len() {
        let forecast = alpha * series[i - 1] + damp * out[i - 1];
        out.push(forecast);
    }
    out
}
