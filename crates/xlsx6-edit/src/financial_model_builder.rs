use std::collections::BTreeMap;

use xlsx6_grid::{
    col_to_letters, BorderKind, CellAddr, CellRect, CellValue, HAlign, SheetId, StoredCell, Style,
    VAlign,
};

use crate::{EngineError, IntoSheetSelector, PivotSummaryFn, WorkbookEngine};

/// Summary aggregation function used by range consolidation and automatic subtotals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConsolidateFunction {
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNums,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl ConsolidateFunction {
    /// Returns the spreadsheet `SUBTOTAL` function number (`1..=11`, or `101..=111` when ignoring hidden rows).
    pub fn subtotal_fn_code(self, ignore_hidden: bool) -> u32 {
        let base = match self {
            ConsolidateFunction::Average => 1,
            ConsolidateFunction::CountNums => 2,
            ConsolidateFunction::Count => 3,
            ConsolidateFunction::Max => 4,
            ConsolidateFunction::Min => 5,
            ConsolidateFunction::Product => 6,
            ConsolidateFunction::StdDev => 7,
            ConsolidateFunction::StdDevP => 8,
            ConsolidateFunction::Sum => 9,
            ConsolidateFunction::Var => 10,
            ConsolidateFunction::VarP => 11,
        };
        if ignore_hidden {
            100 + base
        } else {
            base
        }
    }

    /// Returns the short human-readable label word (such as `"Sum"` or `"Average"`) for subtotal rows.
    pub fn label_word(self) -> &'static str {
        match self {
            ConsolidateFunction::Sum => "Sum",
            ConsolidateFunction::Count => "Count",
            ConsolidateFunction::Average => "Average",
            ConsolidateFunction::Max => "Max",
            ConsolidateFunction::Min => "Min",
            ConsolidateFunction::Product => "Product",
            ConsolidateFunction::CountNums => "CountNums",
            ConsolidateFunction::StdDev => "StdDev",
            ConsolidateFunction::StdDevP => "StdDevp",
            ConsolidateFunction::Var => "Var",
            ConsolidateFunction::VarP => "Varp",
        }
    }

    fn aggregate_slice(self, cells: &[CellValue]) -> Option<f64> {
        let non_blank = cells.iter().filter(|v| !v.is_blank()).count();
        let nums: Vec<f64> = cells
            .iter()
            .filter_map(|v| match v {
                CellValue::Number(n) if n.is_finite() => Some(*n),
                _ => None,
            })
            .collect();

        match self {
            ConsolidateFunction::Count => Some(non_blank as f64),
            ConsolidateFunction::CountNums => Some(nums.len() as f64),
            ConsolidateFunction::Sum => {
                if nums.is_empty() {
                    None
                } else {
                    Some(nums.iter().sum())
                }
            }
            ConsolidateFunction::Average => {
                if nums.is_empty() {
                    None
                } else {
                    Some(nums.iter().sum::<f64>() / (nums.len() as f64))
                }
            }
            ConsolidateFunction::Max => {
                if nums.is_empty() {
                    None
                } else {
                    Some(nums.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                }
            }
            ConsolidateFunction::Min => {
                if nums.is_empty() {
                    None
                } else {
                    Some(nums.iter().copied().fold(f64::INFINITY, f64::min))
                }
            }
            ConsolidateFunction::Product => {
                if nums.is_empty() {
                    None
                } else {
                    Some(nums.iter().product())
                }
            }
            ConsolidateFunction::Var => {
                if nums.len() < 2 {
                    None
                } else {
                    let m = nums.iter().sum::<f64>() / (nums.len() as f64);
                    let ss: f64 = nums.iter().map(|&x| (x - m).powi(2)).sum();
                    Some(ss / ((nums.len() - 1) as f64))
                }
            }
            ConsolidateFunction::VarP => {
                if nums.is_empty() {
                    None
                } else {
                    let m = nums.iter().sum::<f64>() / (nums.len() as f64);
                    let ss: f64 = nums.iter().map(|&x| (x - m).powi(2)).sum();
                    Some(ss / (nums.len() as f64))
                }
            }
            ConsolidateFunction::StdDev => self.aggregate_slice_var_sqrt(cells, false),
            ConsolidateFunction::StdDevP => self.aggregate_slice_var_sqrt(cells, true),
        }
    }

    fn aggregate_slice_var_sqrt(self, cells: &[CellValue], pop: bool) -> Option<f64> {
        let base = if pop {
            ConsolidateFunction::VarP
        } else {
            ConsolidateFunction::Var
        };
        base.aggregate_slice(cells).map(|v| v.sqrt())
    }
}

impl From<PivotSummaryFn> for ConsolidateFunction {
    fn from(p: PivotSummaryFn) -> Self {
        match p {
            PivotSummaryFn::Sum => ConsolidateFunction::Sum,
            PivotSummaryFn::Count => ConsolidateFunction::Count,
            PivotSummaryFn::Average => ConsolidateFunction::Average,
            PivotSummaryFn::Max => ConsolidateFunction::Max,
            PivotSummaryFn::Min => ConsolidateFunction::Min,
            PivotSummaryFn::Product => ConsolidateFunction::Product,
            PivotSummaryFn::CountNums => ConsolidateFunction::CountNums,
            PivotSummaryFn::StdDev => ConsolidateFunction::StdDev,
            PivotSummaryFn::StdDevP => ConsolidateFunction::StdDevP,
            PivotSummaryFn::Var => ConsolidateFunction::Var,
            PivotSummaryFn::VarP => ConsolidateFunction::VarP,
        }
    }
}

/// Options controlling aggregation function and label alignment for multi-range consolidation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsolidateOptions {
    pub function: ConsolidateFunction,
    pub use_top_row_labels: bool,
    pub use_left_column_labels: bool,
}

impl Default for ConsolidateOptions {
    fn default() -> Self {
        Self {
            function: ConsolidateFunction::Sum,
            use_top_row_labels: true,
            use_left_column_labels: true,
        }
    }
}

/// Specification for inserting automatic grouped `SUBTOTAL` rows into a table range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtotalSpec {
    pub group_by_col_offset: u16,
    pub function: ConsolidateFunction,
    pub target_col_offsets: Vec<u16>,
    pub ignore_hidden_rows: bool,
    pub summary_below_data: bool,
    pub include_grand_total: bool,
}

/// Input parameters for generating a periodic loan amortization schedule worksheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoanAmortizationParams {
    pub principal: f64,
    pub annual_interest_rate: f64,
    pub payments_per_year: u32,
    pub term_years: u32,
    pub extra_payment_per_period: f64,
}

/// Input parameters for generating a multi-method asset depreciation schedule worksheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepreciationScheduleParams {
    pub asset_cost: f64,
    pub salvage_value: f64,
    pub useful_life_years: u32,
    pub ddb_factor: f64,
}

/// Input assumptions for building a Discounted Cash Flow (DCF) valuation and sensitivity sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct DcfValuationParams {
    pub projected_fcfs: Vec<f64>,
    pub base_wacc: f64,
    pub base_terminal_growth: f64,
    pub net_debt: f64,
    pub diluted_shares: f64,
    pub wacc_grid: Vec<f64>,
    pub terminal_growth_grid: Vec<f64>,
}

fn plain_label_text(v: &CellValue) -> String {
    match v {
        CellValue::Blank => String::new(),
        CellValue::Text(s) => s.trim().to_owned(),
        CellValue::Number(n) if n.is_finite() => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        CellValue::Error(e) => e.as_excel_str().to_owned(),
        CellValue::Number(_) => String::new(),
    }
}

impl WorkbookEngine {
    /// Consolidates multiple source ranges into `dest_sheet` starting at `dest_top_left`.
    pub fn consolidate_ranges_to_sheet(
        &mut self,
        sources: &[(SheetId, CellRect)],
        dest_sheet: impl IntoSheetSelector,
        dest_top_left: CellAddr,
        options: ConsolidateOptions,
    ) -> Result<CellRect, EngineError> {
        if sources.is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "consolidation requires at least one source range".to_owned(),
            ));
        }
        let dst_sid = dest_sheet.resolve_sheet(self)?;
        for &(ssid, _) in sources {
            if (ssid.0 as usize) >= self.sheets.len() {
                return Err(EngineError::SheetNotFound(format!("SheetId({})", ssid.0)));
            }
        }

        if !options.use_top_row_labels && !options.use_left_column_labels {
            let max_h = sources
                .iter()
                .map(|(_, r)| r.max_row - r.min_row + 1)
                .max()
                .unwrap_or(1);
            let max_w = sources
                .iter()
                .map(|(_, r)| r.max_col - r.min_col + 1)
                .max()
                .unwrap_or(1);
            let out_rect = CellRect {
                min_row: dest_top_left.row,
                min_col: dest_top_left.col,
                max_row: dest_top_left.row + max_h - 1,
                max_col: dest_top_left.col + max_w - 1,
            };

            for r in out_rect.min_row..=out_rect.max_row {
                for c in out_rect.min_col..=out_rect.max_col {
                    self.verify_sheet_cell_write_allowed(dst_sid, CellAddr { row: r, col: c })?;
                }
            }

            let mut matrix: Vec<Vec<Option<f64>>> =
                vec![vec![None; max_w as usize]; max_h as usize];
            for dr in 0..max_h {
                for dc in 0..max_w {
                    let mut bucket = Vec::with_capacity(sources.len());
                    for &(ssid, srect) in sources {
                        let sr = srect.min_row + dr;
                        let sc = srect.min_col + dc;
                        if sr <= srect.max_row && sc <= srect.max_col {
                            bucket.push(
                                self.sheets[ssid.0 as usize]
                                    .get_value(CellAddr { row: sr, col: sc }),
                            );
                        }
                    }
                    matrix[dr as usize][dc as usize] = options.function.aggregate_slice(&bucket);
                }
            }

            self.run_checkpointed_edit(|eng| {
                let s_idx = dst_sid.0 as usize;
                for (ri, row_vals) in matrix.into_iter().enumerate() {
                    for (ci, vo) in row_vals.into_iter().enumerate() {
                        let addr = CellAddr {
                            row: dest_top_left.row + (ri as u32),
                            col: dest_top_left.col + (ci as u16),
                        };
                        let st = eng.sheets[s_idx]
                            .get(addr)
                            .map(|c| c.style)
                            .unwrap_or_default();
                        eng.sheets[s_idx].set_cell(
                            addr,
                            StoredCell {
                                raw_formula: None,
                                value: vo.map(CellValue::Number).unwrap_or(CellValue::Blank),
                                style: st,
                                is_spill_ghost: false,
                            },
                        );
                    }
                }
                eng.rebuild_all_formula_bindings_and_recalc();
                Ok(())
            })?;

            return Ok(out_rect);
        }

        let mut row_keys_ordered: Vec<String> = Vec::new();
        let mut col_keys_ordered: Vec<String> = Vec::new();
        let mut buckets: BTreeMap<(String, String), Vec<CellValue>> = BTreeMap::new();

        for &(ssid, srect) in sources {
            let sh = &self.sheets[ssid.0 as usize];
            let data_r0 = if options.use_top_row_labels {
                srect.min_row + 1
            } else {
                srect.min_row
            };
            let data_c0 = if options.use_left_column_labels {
                srect.min_col + 1
            } else {
                srect.min_col
            };
            if data_r0 > srect.max_row || data_c0 > srect.max_col {
                continue;
            }

            let mut local_col_labels: Vec<String> = Vec::new();
            for c in data_c0..=srect.max_col {
                let lbl = if options.use_top_row_labels {
                    plain_label_text(&sh.get_value(CellAddr {
                        row: srect.min_row,
                        col: c,
                    }))
                } else {
                    format!("C{}", c - data_c0 + 1)
                };
                if !lbl.is_empty()
                    && !col_keys_ordered
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(&lbl))
                {
                    col_keys_ordered.push(lbl.clone());
                }
                local_col_labels.push(lbl);
            }

            for r in data_r0..=srect.max_row {
                let r_lbl = if options.use_left_column_labels {
                    plain_label_text(&sh.get_value(CellAddr {
                        row: r,
                        col: srect.min_col,
                    }))
                } else {
                    format!("R{}", r - data_r0 + 1)
                };
                if r_lbl.is_empty() {
                    continue;
                }
                if !row_keys_ordered
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&r_lbl))
                {
                    row_keys_ordered.push(r_lbl.clone());
                }

                for (c_off, c_lbl) in local_col_labels.iter().enumerate() {
                    if c_lbl.is_empty() {
                        continue;
                    }
                    let val = sh.get_value(CellAddr {
                        row: r,
                        col: data_c0 + (c_off as u16),
                    });
                    buckets
                        .entry((r_lbl.to_uppercase(), c_lbl.to_uppercase()))
                        .or_default()
                        .push(val);
                }
            }
        }

        let hdr_row_off = u32::from(options.use_top_row_labels);
        let hdr_col_off = u16::from(options.use_left_column_labels);
        let total_rows = (hdr_row_off + (row_keys_ordered.len() as u32)).max(1);
        let total_cols = (hdr_col_off + (col_keys_ordered.len() as u16)).max(1);

        let out_rect = CellRect {
            min_row: dest_top_left.row,
            min_col: dest_top_left.col,
            max_row: dest_top_left.row + total_rows - 1,
            max_col: dest_top_left.col + total_cols - 1,
        };

        for r in out_rect.min_row..=out_rect.max_row {
            for c in out_rect.min_col..=out_rect.max_col {
                self.verify_sheet_cell_write_allowed(dst_sid, CellAddr { row: r, col: c })?;
            }
        }

        self.run_checkpointed_edit(|eng| {
            let s_idx = dst_sid.0 as usize;
            if options.use_top_row_labels {
                for (ci, cl) in col_keys_ordered.iter().enumerate() {
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: dest_top_left.row,
                            col: dest_top_left.col + hdr_col_off + (ci as u16),
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(cl.clone()),
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            for (ri, rl) in row_keys_ordered.iter().enumerate() {
                let dst_r = dest_top_left.row + hdr_row_off + (ri as u32);
                if options.use_left_column_labels {
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: dst_r,
                            col: dest_top_left.col,
                        },
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(rl.clone()),
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                    );
                }
                for (ci, cl) in col_keys_ordered.iter().enumerate() {
                    let dst_c = dest_top_left.col + hdr_col_off + (ci as u16);
                    let agg_v = buckets
                        .get(&(rl.to_uppercase(), cl.to_uppercase()))
                        .and_then(|vals| options.function.aggregate_slice(vals));
                    eng.sheets[s_idx].set_cell(
                        CellAddr {
                            row: dst_r,
                            col: dst_c,
                        },
                        StoredCell {
                            raw_formula: None,
                            value: agg_v.map(CellValue::Number).unwrap_or(CellValue::Blank),
                            style: Default::default(),
                            is_spill_ghost: false,
                        },
                    );
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok(out_rect)
    }

    /// Inserts grouped `SUBTOTAL` summary rows and outline levels across `rect`.
    pub fn insert_automatic_subtotals(
        &mut self,
        sheet: impl IntoSheetSelector,
        rect: CellRect,
        has_headers: bool,
        spec: &SubtotalSpec,
    ) -> Result<CellRect, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        let col_cnt = rect.max_col - rect.min_col + 1;
        if spec.group_by_col_offset >= col_cnt {
            return Err(EngineError::InvalidActionPayload(
                "subtotal group_by_col_offset exceeds range width".to_owned(),
            ));
        }

        let data_start = if has_headers {
            rect.min_row + 1
        } else {
            rect.min_row
        };
        if data_start > rect.max_row {
            return Ok(rect);
        }

        let s_idx = sid.0 as usize;
        let key_col = rect.min_col + spec.group_by_col_offset;
        let fn_code = spec.function.subtotal_fn_code(spec.ignore_hidden_rows);

        let mut source_rows: Vec<(String, Vec<StoredCell>)> = Vec::new();
        for r in data_start..=rect.max_row {
            let key = plain_label_text(&self.sheets[s_idx].get_value(CellAddr {
                row: r,
                col: key_col,
            }));
            let mut row_cells = Vec::with_capacity(col_cnt as usize);
            for c in rect.min_col..=rect.max_col {
                let mut cell = self.sheets[s_idx]
                    .get(CellAddr { row: r, col: c })
                    .cloned()
                    .unwrap_or_default();
                cell.is_spill_ghost = false;
                row_cells.push(cell);
            }
            source_rows.push((key, row_cells));
        }

        if source_rows.is_empty() {
            return Ok(rect);
        }

        let mut groups: Vec<(String, Vec<Vec<StoredCell>>)> = Vec::new();
        for (k, row_cells) in source_rows {
            if let Some(last) = groups.last_mut() {
                if last.0.eq_ignore_ascii_case(&k) {
                    last.1.push(row_cells);
                    continue;
                }
            }
            groups.push((k, vec![row_cells]));
        }

        let added_rows = (groups.len() as u32) + u32::from(spec.include_grand_total);
        let new_max_row = rect.max_row + added_rows;
        let out_rect = CellRect {
            min_row: rect.min_row,
            min_col: rect.min_col,
            max_row: new_max_row,
            max_col: rect.max_col,
        };

        for r in data_start..=new_max_row {
            for c in rect.min_col..=rect.max_col {
                self.verify_sheet_cell_write_allowed(sid, CellAddr { row: r, col: c })?;
            }
        }

        self.run_checkpointed_edit(|eng| {
            let bold_st = Style::new().font("Liberation Sans", 11.0).bold();
            let bold_sid = eng.styles.intern_style(&bold_st);
            let mut cur_r = data_start;
            let mut detail_ranges: Vec<(u32, u32)> = Vec::new();

            for (g_key, g_rows) in groups {
                let g_len = g_rows.len() as u32;
                if spec.summary_below_data {
                    let g_r0 = cur_r;
                    let g_r1 = cur_r + g_len - 1;
                    for r_cells in g_rows {
                        for (c_off, cell) in r_cells.into_iter().enumerate() {
                            eng.sheets[s_idx].set_cell(
                                CellAddr {
                                    row: cur_r,
                                    col: rect.min_col + (c_off as u16),
                                },
                                cell,
                            );
                        }
                        cur_r += 1;
                    }
                    detail_ranges.push((g_r0, g_r1));

                    let sum_r = cur_r;
                    for c_off in 0..col_cnt {
                        let c = rect.min_col + c_off;
                        let cell = if c_off == spec.group_by_col_offset {
                            StoredCell {
                                raw_formula: None,
                                value: CellValue::Text(format!(
                                    "{} {}",
                                    g_key,
                                    spec.function.label_word()
                                )),
                                style: bold_sid,
                                is_spill_ghost: false,
                            }
                        } else if spec.target_col_offsets.contains(&c_off) {
                            let col_let = col_to_letters(c);
                            StoredCell {
                                raw_formula: Some(format!(
                                    "=SUBTOTAL({}, {}{}:{}{})",
                                    fn_code, col_let, g_r0, col_let, g_r1
                                )),
                                value: CellValue::Blank,
                                style: bold_sid,
                                is_spill_ghost: false,
                            }
                        } else {
                            StoredCell::default()
                        };
                        eng.sheets[s_idx].set_cell(CellAddr { row: sum_r, col: c }, cell);
                    }
                    cur_r += 1;
                } else {
                    let sum_r = cur_r;
                    let g_r0 = cur_r + 1;
                    let g_r1 = g_r0 + g_len - 1;
                    for c_off in 0..col_cnt {
                        let c = rect.min_col + c_off;
                        let cell = if c_off == spec.group_by_col_offset {
                            StoredCell {
                                raw_formula: None,
                                value: CellValue::Text(format!(
                                    "{} {}",
                                    g_key,
                                    spec.function.label_word()
                                )),
                                style: bold_sid,
                                is_spill_ghost: false,
                            }
                        } else if spec.target_col_offsets.contains(&c_off) {
                            let col_let = col_to_letters(c);
                            StoredCell {
                                raw_formula: Some(format!(
                                    "=SUBTOTAL({}, {}{}:{}{})",
                                    fn_code, col_let, g_r0, col_let, g_r1
                                )),
                                value: CellValue::Blank,
                                style: bold_sid,
                                is_spill_ghost: false,
                            }
                        } else {
                            StoredCell::default()
                        };
                        eng.sheets[s_idx].set_cell(CellAddr { row: sum_r, col: c }, cell);
                    }
                    cur_r += 1;
                    for r_cells in g_rows {
                        for (c_off, cell) in r_cells.into_iter().enumerate() {
                            eng.sheets[s_idx].set_cell(
                                CellAddr {
                                    row: cur_r,
                                    col: rect.min_col + (c_off as u16),
                                },
                                cell,
                            );
                        }
                        cur_r += 1;
                    }
                    detail_ranges.push((g_r0, g_r1));
                }
            }

            if spec.include_grand_total {
                let gt_r = cur_r;
                let span_end = gt_r - 1;
                for c_off in 0..col_cnt {
                    let c = rect.min_col + c_off;
                    let cell = if c_off == spec.group_by_col_offset {
                        StoredCell {
                            raw_formula: None,
                            value: CellValue::Text(format!("Grand {}", spec.function.label_word())),
                            style: bold_sid,
                            is_spill_ghost: false,
                        }
                    } else if spec.target_col_offsets.contains(&c_off) {
                        let col_let = col_to_letters(c);
                        StoredCell {
                            raw_formula: Some(format!(
                                "=SUBTOTAL({}, {}{}:{}{})",
                                fn_code, col_let, data_start, col_let, span_end
                            )),
                            value: CellValue::Blank,
                            style: bold_sid,
                            is_spill_ghost: false,
                        }
                    } else {
                        StoredCell::default()
                    };
                    eng.sheets[s_idx].set_cell(CellAddr { row: gt_r, col: c }, cell);
                }
            }

            let outline = eng
                .editor_meta
                .sheet_outlines
                .entry(sid)
                .or_insert_with(crate::SheetOutlineSpec::new);
            outline.summary_below = spec.summary_below_data;
            for r in data_start..=new_max_row {
                outline.row_levels.insert(r, 1);
            }
            for (r0, r1) in detail_ranges {
                for r in r0..=r1 {
                    outline.row_levels.insert(r, 2);
                }
            }

            eng.rebuild_all_formula_bindings_and_recalc();
            Ok(())
        })?;

        Ok(out_rect)
    }

    /// Generates a new worksheet containing a formula-driven loan amortization schedule.
    pub fn build_loan_amortization_schedule_sheet(
        &mut self,
        sheet_name: &str,
        params: LoanAmortizationParams,
    ) -> Result<(SheetId, CellRect), EngineError> {
        if params.principal <= 0.0 || params.payments_per_year == 0 || params.term_years == 0 {
            return Err(EngineError::InvalidActionPayload(
                "loan amortization requires positive principal, payments_per_year, and term_years"
                    .to_owned(),
            ));
        }
        let sid = self.insert_sheet_at(self.sheets.len(), sheet_name)?;
        let n_periods = params.payments_per_year * params.term_years;

        let hdr_st = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#1F4E78")
            .align_center();
        let money_st = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("$#,##0.00")
            .align_h(HAlign::Right)
            .align_v(VAlign::Center)
            .border_all(BorderKind::Thin, "#D9D9D9");
        let pct_st = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("0.00%")
            .align_h(HAlign::Right);
        let int_st = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("0")
            .align_center();

        {
            let mut sh = self.sheet_mut(sid)?;
            sh.col_widths(&[("A:G", 16.5)])?
                .put("A1", "Principal")?
                .put_styled("B1", params.principal, &money_st)?
                .put("A2", "Annual Rate")?
                .put_styled("B2", params.annual_interest_rate, &pct_st)?
                .put("A3", "Payments / Year")?
                .put_styled("B3", params.payments_per_year as i64, &int_st)?
                .put("A4", "Term (Years)")?
                .put_styled("B4", params.term_years as i64, &int_st)?
                .put("D1", "Extra Payment")?
                .put_styled("E1", params.extra_payment_per_period.max(0.0), &money_st)?
                .put("D2", "Scheduled Payment")?
                .put_styled("E2", "=-PMT(B2/B3, B3*B4, B1)", &money_st)?
                .put("D3", "Total Interest")?
                .put_styled("E3", format!("=SUM(E7:E{})", 6 + n_periods), &money_st)?;

            let headers = [
                ("A6", "Period"),
                ("B6", "Beginning Balance"),
                ("C6", "Scheduled Payment"),
                ("D6", "Extra Payment"),
                ("E6", "Interest"),
                ("F6", "Principal"),
                ("G6", "Ending Balance"),
            ];
            for &(cell, title) in &headers {
                sh.put_styled(cell, title, &hdr_st)?;
            }

            for p in 1..=n_periods {
                let r = 6 + p;
                let beg_f = if p == 1 {
                    "=B1".to_owned()
                } else {
                    format!("=G{}", r - 1)
                };
                sh.put_styled((r, 1), p as i64, &int_st)?
                    .put_styled((r, 2), beg_f, &money_st)?
                    .put_styled(
                        (r, 3),
                        format!("=IF(B{r}<=0, 0, MIN($E$2, B{r}*(1+$B$2/$B$3)))"),
                        &money_st,
                    )?
                    .put_styled(
                        (r, 4),
                        format!("=IF(B{r}<=0, 0, MIN($E$1, MAX(0, B{r}+E{r}-C{r})))"),
                        &money_st,
                    )?
                    .put_styled((r, 5), format!("=B{r}*($B$2/$B$3)"), &money_st)?
                    .put_styled((r, 6), format!("=C{r}+D{r}-E{r}"), &money_st)?
                    .put_styled((r, 7), format!("=MAX(0, B{r}-F{r})"), &money_st)?;
            }
        }

        let rect = CellRect {
            min_row: 6,
            min_col: 1,
            max_row: 6 + n_periods,
            max_col: 7,
        };
        Ok((sid, rect))
    }

    /// Generates a new worksheet comparing straight-line, sum-of-years-digits, and DDB depreciation.
    pub fn build_depreciation_schedule_sheet(
        &mut self,
        sheet_name: &str,
        params: DepreciationScheduleParams,
    ) -> Result<(SheetId, CellRect), EngineError> {
        if params.asset_cost <= 0.0 || params.useful_life_years == 0 {
            return Err(EngineError::InvalidActionPayload(
                "depreciation schedule requires positive asset_cost and useful_life_years"
                    .to_owned(),
            ));
        }
        let sid = self.insert_sheet_at(self.sheets.len(), sheet_name)?;
        let hdr_st = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#2F5597")
            .align_center();
        let money_st = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("$#,##0.00")
            .align_h(HAlign::Right);

        {
            let mut sh = self.sheet_mut(sid)?;
            sh.col_widths(&[("A:E", 18.0)])?
                .put("A1", "Asset Cost")?
                .put_styled("B1", params.asset_cost, &money_st)?
                .put("A2", "Salvage Value")?
                .put_styled("B2", params.salvage_value, &money_st)?
                .put("A3", "Useful Life (Years)")?
                .put("B3", params.useful_life_years as i64)?
                .put("A4", "DDB Factor")?
                .put("B4", params.ddb_factor.max(1.0))?;

            for &(c, lbl) in &[
                ("A6", "Year"),
                ("B6", "SLN"),
                ("C6", "SYD"),
                ("D6", "DDB"),
                ("E6", "DDB Book Value"),
            ] {
                sh.put_styled(c, lbl, &hdr_st)?;
            }

            for yr in 1..=params.useful_life_years {
                let r = 6 + yr;
                let bv_f = if yr == 1 {
                    format!("=$B$1-D{r}")
                } else {
                    format!("=E{}-D{r}", r - 1)
                };
                sh.put((r, 1), yr as i64)?
                    .put_styled((r, 2), "=SLN($B$1, $B$2, $B$3)", &money_st)?
                    .put_styled((r, 3), format!("=SYD($B$1, $B$2, $B$3, A{r})"), &money_st)?
                    .put_styled(
                        (r, 4),
                        format!("=DDB($B$1, $B$2, $B$3, A{r}, $B$4)"),
                        &money_st,
                    )?
                    .put_styled((r, 5), bv_f, &money_st)?;
            }
        }

        Ok((
            sid,
            CellRect {
                min_row: 6,
                min_col: 1,
                max_row: 6 + params.useful_life_years,
                max_col: 5,
            },
        ))
    }

    /// Generates a new worksheet with a formula-driven DCF valuation model and WACC/growth sensitivity grid.
    pub fn build_dcf_valuation_sensitivity_sheet(
        &mut self,
        sheet_name: &str,
        params: &DcfValuationParams,
    ) -> Result<(SheetId, CellRect), EngineError> {
        if params.projected_fcfs.is_empty()
            || params.wacc_grid.is_empty()
            || params.terminal_growth_grid.is_empty()
        {
            return Err(EngineError::InvalidActionPayload(
                "DCF model requires non-empty projected_fcfs, wacc_grid, and terminal_growth_grid"
                    .to_owned(),
            ));
        }

        let sid = self.insert_sheet_at(self.sheets.len(), sheet_name)?;
        let n_yrs = params.projected_fcfs.len();
        let last_fcf_col = col_to_letters(1 + (n_yrs as u16));

        let hdr_st = Style::new()
            .font("Liberation Sans", 11.0)
            .bold()
            .color("#FFFFFF")
            .fill("#1F4E78")
            .align_center();
        let money_st = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("$#,##0.00")
            .align_h(HAlign::Right);
        let pct_st = Style::new()
            .font("Liberation Sans", 11.0)
            .num_fmt("0.00%")
            .align_h(HAlign::Right);

        {
            let mut sh = self.sheet_mut(sid)?;
            sh.put("A1", "Base WACC")?
                .put_styled("B1", params.base_wacc, &pct_st)?
                .put("A2", "Terminal Growth")?
                .put_styled("B2", params.base_terminal_growth, &pct_st)?
                .put("A3", "Net Debt")?
                .put_styled("B3", params.net_debt, &money_st)?
                .put("A4", "Diluted Shares")?
                .put("B4", params.diluted_shares.max(1.0))?;

            sh.put_styled("A6", "Year", &hdr_st)?
                .put_styled("A7", "Projected FCF", &hdr_st)?;
            for (i, &fcf) in params.projected_fcfs.iter().enumerate() {
                let c = 2 + (i as u16);
                sh.put_styled((6, c), (i + 1) as i64, &hdr_st)?.put_styled(
                    (7, c),
                    fcf,
                    &money_st,
                )?;
            }

            sh.put("D1", "PV of Explicit FCFs")?
                .put_styled("E1", format!("=NPV(B1, B7:{}7)", last_fcf_col), &money_st)?
                .put("D2", "PV of Terminal Value")?
                .put_styled(
                    "E2",
                    format!("=({last_fcf_col}7*(1+B2)/(B1-B2))/((1+B1)^{n_yrs})"),
                    &money_st,
                )?
                .put("D3", "Enterprise Value")?
                .put_styled("E3", "=E1+E2", &money_st)?
                .put("D4", "Implied Share Price")?
                .put_styled("E4", "=(E3-B3)/B4", &money_st)?;

            let mat_r0 = 10u32;
            sh.put_styled((mat_r0, 1), "=E3", &hdr_st)?;
            for (ci, &tg) in params.terminal_growth_grid.iter().enumerate() {
                sh.put_styled((mat_r0, 2 + (ci as u16)), tg, &pct_st)?;
            }
            for (ri, &wacc) in params.wacc_grid.iter().enumerate() {
                sh.put_styled((mat_r0 + 1 + (ri as u32), 1), wacc, &pct_st)?;
            }
        }

        let mat_rect = CellRect {
            min_row: 10,
            min_col: 1,
            max_row: 10 + (params.wacc_grid.len() as u32),
            max_col: 1 + (params.terminal_growth_grid.len() as u16),
        };
        let _ = self.materialize_data_table_2d(sid, mat_rect, "B2", "B1")?;
        Ok((sid, mat_rect))
    }
}
