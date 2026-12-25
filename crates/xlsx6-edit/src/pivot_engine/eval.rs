use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use xlsx6_grid::{
    apply_single_dxf, lookup_builtin_table_or_pivot_style, CellAddr, CellRect, CellValue,
    DxfCascadeMask, SheetId, StoredCell, Style, TableStyleElementKind,
};

use crate::{EngineError, WorkbookEngine};

use super::{
    bucket_cell_value, eval_calc_pivot_tokens, tokenize_calc_pivot_formula, BucketKey, CalcToken,
    EvaluatedPivotCube, EvaluatedPivotRow, FieldBucketing, MetricAccumulator, PivotBaseItem,
    PivotFieldSortMode, PivotLayoutForm, PivotSlicerSpec, PivotSource, PivotTableSpec,
    ShowValuesAs,
};

impl WorkbookEngine {
    fn resolve_pivot_source_rect(
        &self,
        source: &PivotSource,
    ) -> Result<(SheetId, CellRect), EngineError> {
        match source {
            PivotSource::Range { sheet, rect } => {
                if (sheet.0 as usize) >= self.sheets.len() {
                    return Err(EngineError::SheetNotFound(format!("SheetId({})", sheet.0)));
                }
                Ok((*sheet, *rect))
            }
            PivotSource::Table { name } => {
                let tbl = self
                    .tables
                    .iter()
                    .find(|t| {
                        t.name.eq_ignore_ascii_case(name)
                            || t.display_name.eq_ignore_ascii_case(name)
                    })
                    .ok_or_else(|| EngineError::TableNotFound(name.clone()))?;
                let max_data_r = tbl.rect.max_row.saturating_sub(tbl.totals_rows);
                Ok((
                    tbl.sheet_id,
                    CellRect {
                        min_row: tbl.rect.min_row,
                        min_col: tbl.rect.min_col,
                        max_row: max_data_r.max(tbl.rect.min_row),
                        max_col: tbl.rect.max_col,
                    },
                ))
            }
        }
    }

    /// Registers or replaces a `PivotTableSpec` in the workbook metadata.
    pub fn upsert_pivot_table(&mut self, spec: PivotTableSpec) -> Result<(), EngineError> {
        if spec.name.trim().is_empty() {
            return Err(EngineError::PivotConfigError(
                "pivot table name cannot be empty".to_owned(),
            ));
        }
        let _ = self.resolve_pivot_source_rect(&spec.source)?;
        self.run_checkpointed_edit(|eng| {
            let key = spec.name.to_uppercase();
            eng.editor_meta.pivot_tables.insert(key, spec);
            Ok(())
        })
    }

    /// Registers or replaces a `PivotSlicerSpec` linked to one or more pivot tables.
    pub fn upsert_pivot_slicer(&mut self, slicer: PivotSlicerSpec) -> Result<(), EngineError> {
        if slicer.name.trim().is_empty() {
            return Err(EngineError::PivotConfigError(
                "pivot slicer name cannot be empty".to_owned(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta
                .pivot_slicers
                .insert(slicer.name.to_uppercase(), slicer);
            Ok(())
        })
    }

    /// Evaluates a `PivotTableSpec` against workbook data into an `EvaluatedPivotCube`.
    pub fn evaluate_pivot_cube(
        &self,
        spec: &PivotTableSpec,
    ) -> Result<EvaluatedPivotCube, EngineError> {
        if spec.value_fields.is_empty() && spec.calculated_fields.is_empty() {
            return Err(EngineError::PivotConfigError(
                "pivot table requires at least one value or calculated field".to_owned(),
            ));
        }

        let (src_sid, src_rect) = self.resolve_pivot_source_rect(&spec.source)?;
        if src_rect.max_row <= src_rect.min_row {
            return Err(EngineError::PivotConfigError(
                "pivot source must contain a header row and at least one data row".to_owned(),
            ));
        }

        let sh = &self.sheets[src_sid.0 as usize];
        let col_cnt = (src_rect.max_col - src_rect.min_col + 1) as usize;
        let mut headers = Vec::with_capacity(col_cnt);
        let mut header_index: HashMap<String, usize> = HashMap::with_capacity(col_cnt);

        for off in 0..col_cnt {
            let c = src_rect.min_col + (off as u16);
            let h_txt = match sh.get_value(CellAddr {
                row: src_rect.min_row,
                col: c,
            }) {
                CellValue::Text(s) if !s.trim().is_empty() => s.trim().to_owned(),
                CellValue::Number(n) => format!("{}", n),
                _ => format!("Column{}", off + 1),
            };
            header_index.insert(h_txt.to_uppercase(), off);
            headers.push(h_txt);
        }

        let lookup_col = |fname: &str| -> Result<usize, EngineError> {
            header_index
                .get(&fname.trim().to_uppercase())
                .copied()
                .ok_or_else(|| {
                    EngineError::PivotConfigError(format!(
                        "field '{}' not found in pivot source headers",
                        fname
                    ))
                })
        };

        let row_col_indices: Vec<usize> = spec
            .row_fields
            .iter()
            .map(|rf| lookup_col(&rf.field_name))
            .collect::<Result<_, _>>()?;
        let col_col_indices: Vec<usize> = spec
            .col_fields
            .iter()
            .map(|cf| lookup_col(&cf.field_name))
            .collect::<Result<_, _>>()?;
        let val_col_indices: Vec<usize> = spec
            .value_fields
            .iter()
            .map(|vf| lookup_col(&vf.field_name))
            .collect::<Result<_, _>>()?;
        let flt_col_indices: Vec<(usize, HashSet<String>)> = spec
            .filter_fields
            .iter()
            .map(|ff| {
                let idx = lookup_col(&ff.field_name)?;
                let up: HashSet<String> =
                    ff.selected_items.iter().map(|s| s.to_uppercase()).collect();
                Ok((idx, up))
            })
            .collect::<Result<_, EngineError>>()?;

        let mut active_slicer_filters: Vec<(usize, HashSet<String>)> = Vec::new();
        for sl in self.editor_meta.pivot_slicers.values() {
            if sl
                .linked_pivots
                .iter()
                .any(|pn| pn.eq_ignore_ascii_case(&spec.name))
            {
                if let Some(ref items) = sl.active_items {
                    if let Ok(cidx) = lookup_col(&sl.field_name) {
                        active_slicer_filters
                            .push((cidx, items.iter().map(|s| s.to_uppercase()).collect()));
                    }
                }
            }
        }

        let compiled_calcs: Vec<(String, Vec<CalcToken>)> = spec
            .calculated_fields
            .iter()
            .map(|cf| {
                let toks = tokenize_calc_pivot_formula(&cf.formula, &headers)
                    .map_err(EngineError::PivotConfigError)?;
                Ok((cf.name.clone(), toks))
            })
            .collect::<Result<_, EngineError>>()?;

        let source_row_count = (src_rect.max_row - src_rect.min_row) as usize;
        let mut filtered_records: Vec<Vec<CellValue>> = Vec::with_capacity(source_row_count);

        'row_scan: for r in (src_rect.min_row + 1)..=src_rect.max_row {
            let mut rec = Vec::with_capacity(col_cnt);
            let mut all_blank = true;
            for off in 0..col_cnt {
                let v = sh.get_value(CellAddr {
                    row: r,
                    col: src_rect.min_col + (off as u16),
                });
                if !v.is_blank() {
                    all_blank = false;
                }
                rec.push(v);
            }
            if all_blank {
                continue;
            }

            for (f_idx, allowed_up) in &flt_col_indices {
                let bk = bucket_cell_value(&rec[*f_idx], &FieldBucketing::None, self.date_system);
                if !allowed_up.contains(&bk.label.to_uppercase()) {
                    continue 'row_scan;
                }
            }
            for (s_idx, allowed_up) in &active_slicer_filters {
                let bk = bucket_cell_value(&rec[*s_idx], &FieldBucketing::None, self.date_system);
                if !allowed_up.contains(&bk.label.to_uppercase()) {
                    continue 'row_scan;
                }
            }

            for (axis_pos, rf) in spec.row_fields.iter().enumerate() {
                if let Some(ref allow) = rf.allowed_items {
                    let bk = bucket_cell_value(
                        &rec[row_col_indices[axis_pos]],
                        &rf.bucketing,
                        self.date_system,
                    );
                    if !allow.iter().any(|a| a.eq_ignore_ascii_case(&bk.label)) {
                        continue 'row_scan;
                    }
                }
            }
            for (axis_pos, cf) in spec.col_fields.iter().enumerate() {
                if let Some(ref allow) = cf.allowed_items {
                    let bk = bucket_cell_value(
                        &rec[col_col_indices[axis_pos]],
                        &cf.bucketing,
                        self.date_system,
                    );
                    if !allow.iter().any(|a| a.eq_ignore_ascii_case(&bk.label)) {
                        continue 'row_scan;
                    }
                }
            }

            filtered_records.push(rec);
        }

        let num_val_metrics = spec.value_fields.len();
        let num_calc_metrics = compiled_calcs.len();
        let total_metrics_per_col = num_val_metrics + num_calc_metrics;

        let mut row_tuples_set: BTreeSet<Vec<BucketKey>> = BTreeSet::new();
        let mut col_tuples_set: BTreeSet<Vec<BucketKey>> = BTreeSet::new();

        let mut cell_accums: HashMap<(Vec<String>, Vec<String>, usize), MetricAccumulator> =
            HashMap::new();
        let mut row_tot_accums: HashMap<(Vec<String>, usize), MetricAccumulator> = HashMap::new();
        let mut col_tot_accums: HashMap<(Vec<String>, usize), MetricAccumulator> = HashMap::new();
        let mut grand_accums: Vec<MetricAccumulator> =
            vec![MetricAccumulator::default(); num_val_metrics];

        let mut cell_raw_sums: HashMap<(Vec<String>, Vec<String>), HashMap<String, f64>> =
            HashMap::new();
        let mut row_raw_sums: HashMap<Vec<String>, HashMap<String, f64>> = HashMap::new();
        let mut col_raw_sums: HashMap<Vec<String>, HashMap<String, f64>> = HashMap::new();
        let mut grand_raw_sums: HashMap<String, f64> = HashMap::new();

        if filtered_records.is_empty() {
            col_tuples_set.insert(Vec::new());
        }

        for rec in &filtered_records {
            let r_bks: Vec<BucketKey> = spec
                .row_fields
                .iter()
                .enumerate()
                .map(|(i, rf)| {
                    bucket_cell_value(&rec[row_col_indices[i]], &rf.bucketing, self.date_system)
                })
                .collect();
            let c_bks: Vec<BucketKey> = spec
                .col_fields
                .iter()
                .enumerate()
                .map(|(i, cf)| {
                    bucket_cell_value(&rec[col_col_indices[i]], &cf.bucketing, self.date_system)
                })
                .collect();

            let r_lbls: Vec<String> = r_bks.iter().map(|b| b.label.clone()).collect();
            let c_lbls: Vec<String> = c_bks.iter().map(|b| b.label.clone()).collect();

            row_tuples_set.insert(r_bks);
            col_tuples_set.insert(c_bks);

            for (m_idx, &v_col) in val_col_indices.iter().enumerate() {
                let v = &rec[v_col];
                cell_accums
                    .entry((r_lbls.clone(), c_lbls.clone(), m_idx))
                    .or_default()
                    .push(v);
                row_tot_accums
                    .entry((r_lbls.clone(), m_idx))
                    .or_default()
                    .push(v);
                col_tot_accums
                    .entry((c_lbls.clone(), m_idx))
                    .or_default()
                    .push(v);
                grand_accums[m_idx].push(v);
            }

            if num_calc_metrics > 0 {
                for (c_off, hdr) in headers.iter().enumerate() {
                    if let CellValue::Number(n) = rec[c_off] {
                        if n.is_finite() {
                            let h_up = hdr.to_uppercase();
                            *cell_raw_sums
                                .entry((r_lbls.clone(), c_lbls.clone()))
                                .or_default()
                                .entry(h_up.clone())
                                .or_insert(0.0) += n;
                            *row_raw_sums
                                .entry(r_lbls.clone())
                                .or_default()
                                .entry(h_up.clone())
                                .or_insert(0.0) += n;
                            *col_raw_sums
                                .entry(c_lbls.clone())
                                .or_default()
                                .entry(h_up.clone())
                                .or_insert(0.0) += n;
                            *grand_raw_sums.entry(h_up).or_insert(0.0) += n;
                        }
                    }
                }
            }
        }

        if col_tuples_set.is_empty() {
            col_tuples_set.insert(Vec::new());
        }

        let mut ordered_col_bks: Vec<Vec<BucketKey>> = col_tuples_set.into_iter().collect();
        if let Some(first_cf) = spec.col_fields.first() {
            if matches!(first_cf.sort_mode, PivotFieldSortMode::Descending) {
                ordered_col_bks.reverse();
            }
        }
        let col_key_tuples: Vec<Vec<String>> = ordered_col_bks
            .iter()
            .map(|t| t.iter().map(|b| b.label.clone()).collect())
            .collect();

        let mut ordered_row_bks: Vec<Vec<BucketKey>> = row_tuples_set.into_iter().collect();
        if let Some(first_rf) = spec.row_fields.first() {
            match &first_rf.sort_mode {
                PivotFieldSortMode::Ascending => {}
                PivotFieldSortMode::Descending => ordered_row_bks.reverse(),
                PivotFieldSortMode::CustomList(order) => {
                    let rank_of = |lbl: &str| -> usize {
                        order
                            .iter()
                            .position(|o| o.eq_ignore_ascii_case(lbl))
                            .unwrap_or(usize::MAX)
                    };
                    ordered_row_bks.sort_by(|a, b| {
                        let ra = a.first().map(|k| rank_of(&k.label)).unwrap_or(usize::MAX);
                        let rb = b.first().map(|k| rank_of(&k.label)).unwrap_or(usize::MAX);
                        ra.cmp(&rb).then_with(|| a.cmp(b))
                    });
                }
                PivotFieldSortMode::ByValueAsc(v_idx) | PivotFieldSortMode::ByValueDesc(v_idx) => {
                    let desc = matches!(first_rf.sort_mode, PivotFieldSortMode::ByValueDesc(_));
                    let m_idx = (*v_idx).min(num_val_metrics.saturating_sub(1));
                    if num_val_metrics > 0 {
                        let sum_fn = spec.value_fields[m_idx].summary_fn;
                        ordered_row_bks.sort_by(|a, b| {
                            let al: Vec<String> = a.iter().map(|k| k.label.clone()).collect();
                            let bl: Vec<String> = b.iter().map(|k| k.label.clone()).collect();
                            let va = row_tot_accums
                                .get(&(al, m_idx))
                                .and_then(|acc| acc.evaluate(sum_fn))
                                .unwrap_or(f64::NEG_INFINITY);
                            let vb = row_tot_accums
                                .get(&(bl, m_idx))
                                .and_then(|acc| acc.evaluate(sum_fn))
                                .unwrap_or(f64::NEG_INFINITY);
                            let ord = va.partial_cmp(&vb).unwrap_or(std::cmp::Ordering::Equal);
                            if desc {
                                ord.reverse().then_with(|| a.cmp(b))
                            } else {
                                ord.then_with(|| a.cmp(b))
                            }
                        });
                    }
                }
            }

            if let Some((top_n, v_idx, largest)) = first_rf.top_n_by_value {
                let m_idx = v_idx.min(num_val_metrics.saturating_sub(1));
                if num_val_metrics > 0 && ordered_row_bks.len() > top_n {
                    let sum_fn = spec.value_fields[m_idx].summary_fn;
                    let mut scored: Vec<(f64, usize)> = ordered_row_bks
                        .iter()
                        .enumerate()
                        .map(|(idx, bks)| {
                            let rl: Vec<String> = bks.iter().map(|k| k.label.clone()).collect();
                            let v = row_tot_accums
                                .get(&(rl, m_idx))
                                .and_then(|acc| acc.evaluate(sum_fn))
                                .unwrap_or(0.0);
                            (v, idx)
                        })
                        .collect();
                    scored.sort_by(|a, b| {
                        let ord = a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal);
                        if largest {
                            ord.reverse()
                        } else {
                            ord
                        }
                    });
                    let keep: HashSet<usize> =
                        scored.into_iter().take(top_n).map(|(_, i)| i).collect();
                    ordered_row_bks = ordered_row_bks
                        .into_iter()
                        .enumerate()
                        .filter_map(|(i, b)| if keep.contains(&i) { Some(b) } else { None })
                        .collect();
                }
            }
        }

        let ordered_row_tuples: Vec<Vec<String>> = ordered_row_bks
            .iter()
            .map(|t| t.iter().map(|b| b.label.clone()).collect())
            .collect();

        let num_col_slots = col_key_tuples.len()
            + usize::from(spec.show_row_grand_totals && !spec.col_fields.is_empty());
        let total_data_cols = num_col_slots * total_metrics_per_col;

        let mut metric_captions = Vec::with_capacity(total_data_cols);
        for c_tuple in &col_key_tuples {
            let prefix = if c_tuple.is_empty() {
                String::new()
            } else {
                format!("{} - ", c_tuple.join(" / "))
            };
            for vf in &spec.value_fields {
                metric_captions.push(format!("{}{}", prefix, vf.effective_caption()));
            }
            for (cf_name, _) in &compiled_calcs {
                metric_captions.push(format!("{}{}", prefix, cf_name));
            }
        }
        if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
            for vf in &spec.value_fields {
                metric_captions.push(format!("Row Total - {}", vf.effective_caption()));
            }
            for (cf_name, _) in &compiled_calcs {
                metric_captions.push(format!("Row Total - {}", cf_name));
            }
        }

        let raw_grand_vals: Vec<Option<f64>> = (0..num_val_metrics)
            .map(|m| grand_accums[m].evaluate(spec.value_fields[m].summary_fn))
            .collect();

        let mut base_matrix: Vec<Vec<Option<f64>>> = Vec::with_capacity(ordered_row_tuples.len());
        for r_tup in &ordered_row_tuples {
            let mut row_vals = Vec::with_capacity(total_data_cols);
            for c_tup in &col_key_tuples {
                for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                    let raw = cell_accums
                        .get(&(r_tup.clone(), c_tup.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn));
                    row_vals.push(raw);
                }
                for (_, toks) in &compiled_calcs {
                    let sums = cell_raw_sums
                        .get(&(r_tup.clone(), c_tup.clone()))
                        .cloned()
                        .unwrap_or_default();
                    row_vals.push(eval_calc_pivot_tokens(toks, &sums));
                }
            }
            if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
                for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                    let raw = row_tot_accums
                        .get(&(r_tup.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn));
                    row_vals.push(raw);
                }
                for (_, toks) in &compiled_calcs {
                    let sums = row_raw_sums.get(r_tup).cloned().unwrap_or_default();
                    row_vals.push(eval_calc_pivot_tokens(toks, &sums));
                }
            }
            base_matrix.push(row_vals);
        }

        let mut running_accum = vec![0.0; total_data_cols];
        let mut transformed_rows: Vec<EvaluatedPivotRow> =
            Vec::with_capacity(ordered_row_tuples.len());

        for (r_idx, r_tup) in ordered_row_tuples.iter().enumerate() {
            let mut out_vals = Vec::with_capacity(total_data_cols);

            for (c_slot_idx, c_tup_opt) in col_key_tuples
                .iter()
                .map(Some)
                .chain(
                    if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
                        vec![None]
                    } else {
                        Vec::new()
                    },
                )
                .enumerate()
            {
                for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                    let flat_col = c_slot_idx * total_metrics_per_col + m_idx;
                    let raw_opt = base_matrix[r_idx][flat_col];
                    let grand_tot = raw_grand_vals[m_idx];
                    let row_tot = row_tot_accums
                        .get(&(r_tup.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn));
                    let col_tot = match c_tup_opt {
                        Some(ct) => col_tot_accums
                            .get(&(ct.clone(), m_idx))
                            .and_then(|acc| acc.evaluate(vf.summary_fn)),
                        None => grand_tot,
                    };

                    let transformed = match &vf.show_values_as {
                        ShowValuesAs::Normal => raw_opt,
                        ShowValuesAs::PercentOfGrandTotal => match (raw_opt, grand_tot) {
                            (Some(v), Some(gt)) if gt.abs() > 1e-15 => Some(v / gt),
                            _ => None,
                        },
                        ShowValuesAs::PercentOfColumnTotal => match (raw_opt, col_tot) {
                            (Some(v), Some(ct)) if ct.abs() > 1e-15 => Some(v / ct),
                            _ => None,
                        },
                        ShowValuesAs::PercentOfRowTotal => match (raw_opt, row_tot) {
                            (Some(v), Some(rt)) if rt.abs() > 1e-15 => Some(v / rt),
                            _ => None,
                        },
                        ShowValuesAs::PercentOfParentRow => {
                            if r_tup.len() <= 1 {
                                match (raw_opt, grand_tot) {
                                    (Some(v), Some(gt)) if gt.abs() > 1e-15 => Some(v / gt),
                                    _ => None,
                                }
                            } else {
                                let prefix = &r_tup[..r_tup.len() - 1];
                                let mut parent_sum = 0.0;
                                for (pr_idx, pr_tup) in ordered_row_tuples.iter().enumerate() {
                                    if pr_tup.starts_with(prefix) {
                                        if let Some(pv) = base_matrix[pr_idx][flat_col] {
                                            parent_sum += pv;
                                        }
                                    }
                                }
                                match raw_opt {
                                    Some(v) if parent_sum.abs() > 1e-15 => Some(v / parent_sum),
                                    _ => None,
                                }
                            }
                        }
                        ShowValuesAs::RunningTotalIn { .. } => {
                            if let Some(v) = raw_opt {
                                running_accum[flat_col] += v;
                            }
                            Some(running_accum[flat_col])
                        }
                        ShowValuesAs::Index => match (raw_opt, grand_tot, row_tot, col_tot) {
                            (Some(v), Some(gt), Some(rt), Some(ct)) if (rt * ct).abs() > 1e-15 => {
                                Some((v * gt) / (rt * ct))
                            }
                            _ => None,
                        },
                        ShowValuesAs::DifferenceFrom {
                            base_field,
                            base_item,
                        }
                        | ShowValuesAs::PercentDifferenceFrom {
                            base_field,
                            base_item,
                        } => {
                            let is_pct = matches!(
                                vf.show_values_as,
                                ShowValuesAs::PercentDifferenceFrom { .. }
                            );
                            let rf_pos = spec
                                .row_fields
                                .iter()
                                .position(|rf| rf.field_name.eq_ignore_ascii_case(base_field))
                                .unwrap_or(0);
                            let ref_row_idx = match base_item {
                                PivotBaseItem::Previous => {
                                    if r_idx > 0 {
                                        Some(r_idx - 1)
                                    } else {
                                        None
                                    }
                                }
                                PivotBaseItem::Next => {
                                    if r_idx + 1 < ordered_row_tuples.len() {
                                        Some(r_idx + 1)
                                    } else {
                                        None
                                    }
                                }
                                PivotBaseItem::Specific(target_lbl) => {
                                    ordered_row_tuples.iter().position(|cand| {
                                        cand.get(rf_pos)
                                            .is_some_and(|s| s.eq_ignore_ascii_case(target_lbl))
                                    })
                                }
                            };
                            match (
                                raw_opt,
                                ref_row_idx.and_then(|ri| base_matrix[ri][flat_col]),
                            ) {
                                (Some(cur), Some(base_v)) => {
                                    if is_pct {
                                        if base_v.abs() > 1e-15 {
                                            Some((cur - base_v) / base_v)
                                        } else {
                                            None
                                        }
                                    } else {
                                        Some(cur - base_v)
                                    }
                                }
                                _ => None,
                            }
                        }
                    };
                    out_vals.push(transformed);
                }

                for c_idx in 0..num_calc_metrics {
                    let flat_col = c_slot_idx * total_metrics_per_col + num_val_metrics + c_idx;
                    out_vals.push(base_matrix[r_idx][flat_col]);
                }
            }

            transformed_rows.push(EvaluatedPivotRow {
                keys: r_tup.clone(),
                is_subtotal: false,
                subtotal_depth: None,
                values: out_vals,
            });
        }

        let mut rows_with_subtotals: Vec<EvaluatedPivotRow> = Vec::new();
        if spec.row_fields.len() >= 2
            && spec.row_fields[0].show_subtotals
            && !transformed_rows.is_empty()
        {
            let mut group_start = 0usize;
            while group_start < transformed_rows.len() {
                let outer_key = transformed_rows[group_start].keys[0].clone();
                let mut group_end = group_start + 1;
                while group_end < transformed_rows.len()
                    && transformed_rows[group_end].keys[0] == outer_key
                {
                    group_end += 1;
                }
                for row in &transformed_rows[group_start..group_end] {
                    rows_with_subtotals.push(row.clone());
                }
                let mut sub_vals = vec![None; total_data_cols];
                for (col, slot) in sub_vals.iter_mut().enumerate() {
                    let mut sum = 0.0;
                    let mut any = false;
                    for row in &transformed_rows[group_start..group_end] {
                        if let Some(v) = row.values[col] {
                            sum += v;
                            any = true;
                        }
                    }
                    if any {
                        *slot = Some(sum);
                    }
                }
                let mut sub_keys = vec![String::new(); spec.row_fields.len()];
                sub_keys[0] = format!("{} Total", outer_key);
                rows_with_subtotals.push(EvaluatedPivotRow {
                    keys: sub_keys,
                    is_subtotal: true,
                    subtotal_depth: Some(0),
                    values: sub_vals,
                });
                group_start = group_end;
            }
        } else {
            rows_with_subtotals = transformed_rows;
        }

        let mut grand_total_values = Vec::with_capacity(total_data_cols);
        for c_tup_opt in col_key_tuples.iter().map(Some).chain(
            if spec.show_row_grand_totals && !spec.col_fields.is_empty() {
                vec![None]
            } else {
                Vec::new()
            },
        ) {
            for (m_idx, vf) in spec.value_fields.iter().enumerate() {
                let raw_gt = match c_tup_opt {
                    Some(ct) => col_tot_accums
                        .get(&(ct.clone(), m_idx))
                        .and_then(|acc| acc.evaluate(vf.summary_fn)),
                    None => raw_grand_vals[m_idx],
                };
                let final_gt = match vf.show_values_as {
                    ShowValuesAs::PercentOfGrandTotal => match (raw_gt, raw_grand_vals[m_idx]) {
                        (Some(v), Some(gt)) if gt.abs() > 1e-15 => Some(v / gt),
                        _ => None,
                    },
                    ShowValuesAs::PercentOfColumnTotal => raw_gt.map(|_| 1.0),
                    _ => raw_gt,
                };
                grand_total_values.push(final_gt);
            }
            for (_, toks) in &compiled_calcs {
                let sums = match c_tup_opt {
                    Some(ct) => col_raw_sums.get(ct).cloned().unwrap_or_default(),
                    None => grand_raw_sums.clone(),
                };
                grand_total_values.push(eval_calc_pivot_tokens(toks, &sums));
            }
        }

        let row_field_headers: Vec<String> = spec
            .row_fields
            .iter()
            .map(|rf| rf.caption.clone().unwrap_or_else(|| rf.field_name.clone()))
            .collect();

        Ok(EvaluatedPivotCube {
            pivot_name: spec.name.clone(),
            source_row_count,
            filtered_row_count: filtered_records.len(),
            row_field_headers,
            col_key_tuples,
            metric_captions,
            rows: rows_with_subtotals,
            grand_total_values,
        })
    }

    /// Looks up a single aggregated metric value (`GETPIVOTDATA`-style) from a named pivot table.
    pub fn query_pivot_data(
        &self,
        pivot_name: &str,
        metric_caption_or_field: &str,
        criteria: &[(&str, &str)],
    ) -> Result<Option<f64>, EngineError> {
        let spec = self
            .editor_meta
            .pivot_tables
            .get(&pivot_name.trim().to_uppercase())
            .ok_or_else(|| {
                EngineError::PivotConfigError(format!("pivot table '{}' not found", pivot_name))
            })?;
        let cube = self.evaluate_pivot_cube(spec)?;

        let mut row_match: BTreeMap<usize, &str> = BTreeMap::new();
        let mut col_match: BTreeMap<usize, &str> = BTreeMap::new();

        for &(fld, item) in criteria {
            if let Some(pos) = spec
                .row_fields
                .iter()
                .position(|rf| rf.field_name.eq_ignore_ascii_case(fld))
            {
                row_match.insert(pos, item);
            } else if let Some(pos) = spec
                .col_fields
                .iter()
                .position(|cf| cf.field_name.eq_ignore_ascii_case(fld))
            {
                col_match.insert(pos, item);
            } else {
                return Ok(None);
            }
        }

        let total_metrics_per_col = spec.value_fields.len() + spec.calculated_fields.len();
        let m_offset = spec
            .value_fields
            .iter()
            .position(|vf| {
                vf.field_name.eq_ignore_ascii_case(metric_caption_or_field)
                    || vf
                        .effective_caption()
                        .eq_ignore_ascii_case(metric_caption_or_field)
            })
            .or_else(|| {
                spec.calculated_fields
                    .iter()
                    .position(|cf| cf.name.eq_ignore_ascii_case(metric_caption_or_field))
                    .map(|idx| spec.value_fields.len() + idx)
            })
            .unwrap_or(0);

        let col_slot =
            if col_match.is_empty() && !spec.col_fields.is_empty() && spec.show_row_grand_totals {
                cube.col_key_tuples.len()
            } else {
                match cube.col_key_tuples.iter().position(|ct| {
                    col_match.iter().all(|(&pos, &want)| {
                        ct.get(pos).is_some_and(|s| s.eq_ignore_ascii_case(want))
                    })
                }) {
                    Some(idx) => idx,
                    None => return Ok(None),
                }
            };

        let flat_col = col_slot * total_metrics_per_col + m_offset;
        if row_match.is_empty() {
            return Ok(cube.grand_total_values.get(flat_col).copied().flatten());
        }

        for row in &cube.rows {
            if row.is_subtotal {
                continue;
            }
            if row_match.iter().all(|(&pos, &want)| {
                row.keys
                    .get(pos)
                    .is_some_and(|s| s.eq_ignore_ascii_case(want))
            }) {
                return Ok(row.values.get(flat_col).copied().flatten());
            }
        }
        Ok(None)
    }

    /// Evaluates a pivot table and writes its formatted headers, data rows, and totals onto its target sheet.
    pub fn materialize_pivot_to_sheet(
        &mut self,
        spec: PivotTableSpec,
    ) -> Result<(CellRect, EvaluatedPivotCube), EngineError> {
        let cube = self.evaluate_pivot_cube(&spec)?;
        let dst_sid = spec.target_sheet;
        if (dst_sid.0 as usize) >= self.sheets.len() {
            return Err(EngineError::SheetNotFound(format!(
                "SheetId({})",
                dst_sid.0
            )));
        }

        let row_hdr_cols = if spec.layout_form == PivotLayoutForm::Compact {
            usize::from(!spec.row_fields.is_empty())
        } else {
            spec.row_fields.len()
        };
        let total_cols = (row_hdr_cols + cube.metric_captions.len()).max(1);
        let total_rows = 1 + cube.rows.len() + usize::from(spec.show_col_grand_totals);

        let out_rect = CellRect {
            min_row: spec.target_top_left.row,
            min_col: spec.target_top_left.col,
            max_row: spec.target_top_left.row + (total_rows as u32) - 1,
            max_col: spec.target_top_left.col + (total_cols as u16) - 1,
        };

        for r in out_rect.min_row..=out_rect.max_row {
            for c in out_rect.min_col..=out_rect.max_col {
                self.verify_sheet_cell_write_allowed(dst_sid, CellAddr { row: r, col: c })?;
            }
        }

        let cube_clone = cube.clone();
        self.run_checkpointed_edit(|eng| {
            let base_st = Style::new().font("Liberation Sans", 11.0);
            let pdef = lookup_builtin_table_or_pivot_style(&spec.style_name);
            let theme_snapshot = eng.styles.theme.clone();

            let build_elem_style = |kind: TableStyleElementKind, num_fmt: Option<&str>| -> Style {
                let mut st = base_st.clone();
                if let Some(ref def) = pdef {
                    if let Some(el) = def.element(kind) {
                        let mut mask = DxfCascadeMask::default();
                        apply_single_dxf(&mut st, &el.dxf, &mut mask, &theme_snapshot);
                    }
                }
                if let Some(nf) = num_fmt {
                    st.num_fmt = Some(nf.to_owned());
                }
                st
            };

            let hdr_style_id = eng
                .styles
                .intern_style(&build_elem_style(TableStyleElementKind::HeaderRow, None));
            let sub_style_id = eng.styles.intern_style(&build_elem_style(
                TableStyleElementKind::FirstSubtotalRow,
                None,
            ));
            let tot_style_id = eng
                .styles
                .intern_style(&build_elem_style(TableStyleElementKind::TotalRow, None));
            let stripe_style_id = eng.styles.intern_style(&build_elem_style(
                TableStyleElementKind::FirstRowStripe,
                None,
            ));
            let plain_style_id = eng
                .styles
                .intern_style(&build_elem_style(TableStyleElementKind::WholeTable, None));

            let s_idx = dst_sid.0 as usize;
            let r0 = spec.target_top_left.row;
            let c0 = spec.target_top_left.col;

            if spec.layout_form == PivotLayoutForm::Compact && !spec.row_fields.is_empty() {
                eng.sheets[s_idx].set_cell(
                    CellAddr { row: r0, col: c0 },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text("Row Labels".to_owned()),
                        style: hdr_style_id,
                        is_spill_ghost: false,
                    },
                );
            } else {
                for (i, rh) in cube_clone.row_field_headers.iter().enumerate() {
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: r0,
                            col: c0 + (i as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(rh.clone()),
                            style: hdr_style_id,
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            for (m_i, cap) in cube_clone.metric_captions.iter().enumerate() {
                eng.sheets[s_idx].set_cell(
                    CellAddr {
                        row: r0,
                        col: c0 + (row_hdr_cols as u16) + (m_i as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: CellValue::Text(cap.clone()),
                        style: hdr_style_id,
                        is_spill_ghost: false,
                    },
                );
            }

            for (row_offset, prow) in cube_clone.rows.iter().enumerate() {
                let cur_r = r0 + 1 + (row_offset as u32);
                let row_sid = if prow.is_subtotal {
                    sub_style_id
                } else if row_offset % 2 == 0 {
                    stripe_style_id
                } else {
                    plain_style_id
                };

                if spec.layout_form == PivotLayoutForm::Compact && !spec.row_fields.is_empty() {
                    let label = prow
                        .keys
                        .iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" > ");
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: cur_r,
                            col: c0,
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(label),
                            style: row_sid,
                            is_spill_ghost: false,
                        },
                    );
                } else {
                    for (k_i, key_s) in prow.keys.iter().enumerate() {
                        eng.sheets[s_idx].set_cell(
                            CellAddr {
                                row: cur_r,
                                col: c0 + (k_i as u16),
                            },
                            StoredCell {
                                raw_formula: None,
                                value: if key_s.is_empty() {
                                    CellValue::Blank
                                } else {
                                    CellValue::Text(key_s.clone())
                                },
                                style: row_sid,
                                is_spill_ghost: false,
                            },
                        );
                    }
                }

                for (v_i, val_opt) in prow.values.iter().enumerate() {
                    let cell_v = match val_opt {
                        Some(n) => CellValue::Number(*n),
                        None => match &spec.empty_cell_display {
                            Some(emp) => CellValue::Text(emp.clone()),
                            None => CellValue::Blank,
                        },
                    };
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: cur_r,
                            col: c0 + (row_hdr_cols as u16) + (v_i as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: cell_v,
                            style: row_sid,
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            if spec.show_col_grand_totals {
                let gt_r = r0 + 1 + (cube_clone.rows.len() as u32);
                if row_hdr_cols > 0 {
                    eng.sheets[s_idx].set_cell(
                        CellAddr { row: gt_r, col: c0 },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text("Grand Total".to_owned()),
                            style: tot_style_id,
                            is_spill_ghost: false,
                        },
                    );
                }
                for (v_i, val_opt) in cube_clone.grand_total_values.iter().enumerate() {
                    let cell_v = match val_opt {
                        Some(n) => CellValue::Number(*n),
                        None => CellValue::Blank,
                    };
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: gt_r,
                            col: c0 + (row_hdr_cols as u16) + (v_i as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: cell_v,
                            style: tot_style_id,
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            eng.editor_meta
                .pivot_tables
                .insert(spec.name.to_uppercase(), spec);
            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok((out_rect, cube))
    }

    /// Extracts all source rows matching `criteria` from a named pivot table into a new detail worksheet.
    pub fn drill_down_pivot_to_sheet(
        &mut self,
        pivot_name: &str,
        detail_sheet_name: &str,
        criteria: &[(&str, &str)],
    ) -> Result<(SheetId, usize), EngineError> {
        let spec = self
            .editor_meta
            .pivot_tables
            .get(&pivot_name.trim().to_uppercase())
            .cloned()
            .ok_or_else(|| {
                EngineError::PivotConfigError(format!("pivot table '{}' not found", pivot_name))
            })?;
        let (src_sid, src_rect) = self.resolve_pivot_source_rect(&spec.source)?;

        let col_cnt = (src_rect.max_col - src_rect.min_col + 1) as usize;
        let mut headers = Vec::with_capacity(col_cnt);
        let mut hdr_map: HashMap<String, (usize, FieldBucketing)> = HashMap::new();

        for off in 0..col_cnt {
            let h = match self.sheets[src_sid.0 as usize].get_value(CellAddr {
                row: src_rect.min_row,
                col: src_rect.min_col + (off as u16),
            }) {
                CellValue::Text(s) => s,
                CellValue::Number(n) => format!("{}", n),
                _ => format!("Column{}", off + 1),
            };
            let bucketing = spec
                .row_fields
                .iter()
                .chain(spec.col_fields.iter())
                .find(|af| af.field_name.eq_ignore_ascii_case(&h))
                .map(|af| af.bucketing.clone())
                .unwrap_or(FieldBucketing::None);
            hdr_map.insert(h.to_uppercase(), (off, bucketing));
            headers.push(h);
        }

        let mut resolved_crit = Vec::new();
        for &(fld, want) in criteria {
            let (idx, bkt) = hdr_map
                .get(&fld.trim().to_uppercase())
                .cloned()
                .ok_or_else(|| {
                    EngineError::PivotConfigError(format!("unknown drill-down field '{}'", fld))
                })?;
            resolved_crit.push((idx, bkt, want.to_owned()));
        }

        let mut matched_rows: Vec<Vec<CellValue>> = Vec::new();
        for r in (src_rect.min_row + 1)..=src_rect.max_row {
            let mut rec = Vec::with_capacity(col_cnt);
            for off in 0..col_cnt {
                rec.push(self.sheets[src_sid.0 as usize].get_value(CellAddr {
                    row: r,
                    col: src_rect.min_col + (off as u16),
                }));
            }
            if resolved_crit.iter().all(|(cidx, bkt, want)| {
                let bk = bucket_cell_value(&rec[*cidx], bkt, self.date_system);
                bk.label.eq_ignore_ascii_case(want)
            }) {
                matched_rows.push(rec);
            }
        }

        let detail_sid = self.insert_sheet_at(self.sheets.len(), detail_sheet_name)?;
        let count = matched_rows.len();
        let s_idx = detail_sid.0 as usize;
        for (c_off, h) in headers.into_iter().enumerate() {
            self.sheets[s_idx].set_cell(
                CellAddr {
                    row: 1,
                    col: 1 + (c_off as u16),
                },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Text(h),
                    style: Default::default(),
                    is_spill_ghost: false,
                },
            );
        }
        for (r_off, rec) in matched_rows.into_iter().enumerate() {
            for (c_off, v) in rec.into_iter().enumerate() {
                self.sheets[s_idx].set_cell(
                    CellAddr {
                        row: 2 + (r_off as u32),
                        col: 1 + (c_off as u16),
                    },
                    StoredCell {
                        raw_formula: None,
                        value: v,
                        style: Default::default(),
                        is_spill_ghost: false,
                    },
                );
            }
        }

        Ok((detail_sid, count))
    }
}
