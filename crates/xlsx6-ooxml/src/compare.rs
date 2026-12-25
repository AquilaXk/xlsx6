use std::collections::BTreeSet;

use xlsx6_grid::{CellAddr, CellValue, SparseSheet, StyleRegistry};

use crate::{decode_xlsx, OoxmlError, OoxmlPackage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiffDomain {
    WorkbookSettings,
    WorkbookView,
    DefinedNames,
    Tables,
    SheetList,
    SheetView,
    ColumnGeometry,
    RowGeometry,
    MergedCells,
    ConditionalFormatting,
    AutoFilter,
    Hyperlinks,
    CellValues,
    CellFormulas,
    CellStyles,
    Dxfs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralMismatch {
    pub domain: DiffDomain,
    pub location: String,
    pub expected: String,
    pub actual: String,
}

/// Options controlling structural OOXML workbook comparison.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct DiffOptions {
    pub numeric_rel_tol: f64,
    pub compare_formulas: bool,
    pub compare_styles: bool,
    pub compare_views: bool,
    pub compare_geometry: bool,
    pub max_mismatches: usize,
}

impl DiffOptions {
    /// Returns default structural comparison options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the relative tolerance used when comparing numeric cell values.
    pub fn with_numeric_rel_tol(mut self, tol: f64) -> Self {
        self.numeric_rel_tol = tol;
        self
    }

    /// Enables or disables formula text comparison.
    pub fn with_compare_formulas(mut self, enabled: bool) -> Self {
        self.compare_formulas = enabled;
        self
    }

    /// Enables or disables cell style comparison.
    pub fn with_compare_styles(mut self, enabled: bool) -> Self {
        self.compare_styles = enabled;
        self
    }

    /// Enables or disables worksheet/workbook view comparison.
    pub fn with_compare_views(mut self, enabled: bool) -> Self {
        self.compare_views = enabled;
        self
    }

    /// Enables or disables row/column geometry comparison.
    pub fn with_compare_geometry(mut self, enabled: bool) -> Self {
        self.compare_geometry = enabled;
        self
    }

    /// Caps the maximum number of mismatches collected before stopping.
    pub fn with_max_mismatches(mut self, max: usize) -> Self {
        self.max_mismatches = max;
        self
    }
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            numeric_rel_tol: 1e-9,
            compare_formulas: true,
            compare_styles: true,
            compare_views: true,
            compare_geometry: true,
            max_mismatches: 256,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkbookDiffReport {
    pub mismatches: Vec<StructuralMismatch>,
    pub compared_sheets: usize,
    pub compared_cells: usize,
}

impl WorkbookDiffReport {
    #[inline]
    pub fn is_identical(&self) -> bool {
        self.mismatches.is_empty()
    }
}

fn push_mismatch(
    report: &mut WorkbookDiffReport,
    opts: &DiffOptions,
    domain: DiffDomain,
    location: impl Into<String>,
    expected: impl Into<String>,
    actual: impl Into<String>,
) {
    if report.mismatches.len() < opts.max_mismatches {
        report.mismatches.push(StructuralMismatch {
            domain,
            location: location.into(),
            expected: expected.into(),
            actual: actual.into(),
        });
    }
}

fn values_approx_equal(a: &CellValue, b: &CellValue, rel_tol: f64) -> bool {
    match (a, b) {
        (CellValue::Blank, CellValue::Blank) => true,
        (CellValue::Bool(x), CellValue::Bool(y)) => x == y,
        (CellValue::Text(x), CellValue::Text(y)) => x == y,
        (CellValue::Error(x), CellValue::Error(y)) => x == y,
        (CellValue::Number(x), CellValue::Number(y)) => {
            if !x.is_finite() || !y.is_finite() {
                x.to_bits() == y.to_bits()
            } else {
                let scale = x.abs().max(y.abs()).max(1.0);
                (x - y).abs() <= rel_tol * scale
            }
        }
        _ => false,
    }
}

fn normalize_formula_for_diff(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let body = s.strip_prefix('=').unwrap_or(s).trim();
    Some(
        body.replace("_xlfn._xlws.", "")
            .replace("_xlfn.", "")
            .replace("_xlpm.", ""),
    )
}

fn compare_resolved_cell_styles(
    a_sheet: &SparseSheet,
    b_sheet: &SparseSheet,
    a_styles: &StyleRegistry,
    b_styles: &StyleRegistry,
    addr: CellAddr,
) -> bool {
    let sid_a = a_sheet
        .get(addr)
        .map(|c| c.style)
        .unwrap_or(xlsx6_grid::StyleId(0));
    let sid_b = b_sheet
        .get(addr)
        .map(|c| c.style)
        .unwrap_or(xlsx6_grid::StyleId(0));
    let st_a = a_styles.resolve_style(sid_a).unwrap_or_default();
    let st_b = b_styles.resolve_style(sid_b).unwrap_or_default();

    st_a.font.name == st_b.font.name
        && st_a.font.size_half_pt == st_b.font.size_half_pt
        && st_a.font.bold == st_b.font.bold
        && st_a.font.italic == st_b.font.italic
        && st_a.font.underline == st_b.font.underline
        && st_a.font.strike == st_b.font.strike
        && st_a.font.color.resolve_argb(&a_styles.theme)
            == st_b.font.color.resolve_argb(&b_styles.theme)
        && st_a.num_fmt == st_b.num_fmt
        && st_a.h_align == st_b.h_align
        && st_a.v_align == st_b.v_align
        && st_a.wrap_text == st_b.wrap_text
        && st_a.indent == st_b.indent
}

pub fn compare_ooxml_packages(
    expected: &OoxmlPackage,
    actual: &OoxmlPackage,
    opts: &DiffOptions,
) -> WorkbookDiffReport {
    let mut report = WorkbookDiffReport::default();

    if expected.date_1904 != actual.date_1904 {
        push_mismatch(
            &mut report,
            opts,
            DiffDomain::WorkbookSettings,
            "workbook.date1904",
            format!("{}", expected.date_1904),
            format!("{}", actual.date_1904),
        );
    }

    if expected.calc_pr.iterate != actual.calc_pr.iterate
        || expected.calc_pr.calc_mode != actual.calc_pr.calc_mode
    {
        push_mismatch(
            &mut report,
            opts,
            DiffDomain::WorkbookSettings,
            "workbook.calcPr",
            format!("{:?}", expected.calc_pr),
            format!("{:?}", actual.calc_pr),
        );
    }

    if opts.compare_views && expected.workbook_view.active_tab != actual.workbook_view.active_tab {
        push_mismatch(
            &mut report,
            opts,
            DiffDomain::WorkbookView,
            "workbookView.activeTab",
            format!("{}", expected.workbook_view.active_tab),
            format!("{}", actual.workbook_view.active_tab),
        );
    }

    if expected.defined_name_records.len() != actual.defined_name_records.len() {
        push_mismatch(
            &mut report,
            opts,
            DiffDomain::DefinedNames,
            "workbook.definedNames.count",
            format!("{}", expected.defined_name_records.len()),
            format!("{}", actual.defined_name_records.len()),
        );
    } else {
        for (idx, (da, db)) in expected
            .defined_name_records
            .iter()
            .zip(actual.defined_name_records.iter())
            .enumerate()
        {
            if da != db {
                push_mismatch(
                    &mut report,
                    opts,
                    DiffDomain::DefinedNames,
                    format!("definedNames[{}]", idx),
                    format!("{:?}", da),
                    format!("{:?}", db),
                );
            }
        }
    }

    if expected.styles.dxfs().len() != actual.styles.dxfs().len() {
        push_mismatch(
            &mut report,
            opts,
            DiffDomain::Dxfs,
            "styles.dxfs.count",
            format!("{}", expected.styles.dxfs().len()),
            format!("{}", actual.styles.dxfs().len()),
        );
    }

    if expected.sheets.len() != actual.sheets.len() {
        push_mismatch(
            &mut report,
            opts,
            DiffDomain::SheetList,
            "workbook.sheets.count",
            format!("{}", expected.sheets.len()),
            format!("{}", actual.sheets.len()),
        );
        return report;
    }

    for (s_idx, (sa, sb)) in expected.sheets.iter().zip(actual.sheets.iter()).enumerate() {
        report.compared_sheets += 1;
        let loc_prefix = format!("sheet[{}]({})", s_idx, sa.name);

        if sa.name != sb.name || sa.visibility != sb.visibility {
            push_mismatch(
                &mut report,
                opts,
                DiffDomain::SheetList,
                format!("{}.meta", loc_prefix),
                format!("name={}, state={:?}", sa.name, sa.visibility),
                format!("name={}, state={:?}", sb.name, sb.visibility),
            );
        }

        if opts.compare_views
            && (sa.show_grid_lines != sb.show_grid_lines
                || sa.sheet_view.show_row_col_headers != sb.sheet_view.show_row_col_headers
                || sa.sheet_view.pane != sb.sheet_view.pane)
        {
            push_mismatch(
                &mut report,
                opts,
                DiffDomain::SheetView,
                format!("{}.sheetView", loc_prefix),
                format!(
                    "grid={}, hdr={}, pane={:?}",
                    sa.show_grid_lines, sa.sheet_view.show_row_col_headers, sa.sheet_view.pane
                ),
                format!(
                    "grid={}, hdr={}, pane={:?}",
                    sb.show_grid_lines, sb.sheet_view.show_row_col_headers, sb.sheet_view.pane
                ),
            );
        }

        if sa.merges != sb.merges {
            push_mismatch(
                &mut report,
                opts,
                DiffDomain::MergedCells,
                format!("{}.merges", loc_prefix),
                format!("{:?}", sa.merges),
                format!("{:?}", sb.merges),
            );
        }

        if sa.conditional_formats.len() != sb.conditional_formats.len() {
            push_mismatch(
                &mut report,
                opts,
                DiffDomain::ConditionalFormatting,
                format!("{}.conditionalFormatting", loc_prefix),
                format!("{} blocks", sa.conditional_formats.len()),
                format!("{} blocks", sb.conditional_formats.len()),
            );
        }

        if sa.auto_filter.as_ref().map(|a| a.range) != sb.auto_filter.as_ref().map(|b| b.range) {
            push_mismatch(
                &mut report,
                opts,
                DiffDomain::AutoFilter,
                format!("{}.autoFilter", loc_prefix),
                format!("{:?}", sa.auto_filter.as_ref().map(|a| a.range)),
                format!("{:?}", sb.auto_filter.as_ref().map(|b| b.range)),
            );
        }

        let hl_eq = sa.hyperlinks.len() == sb.hyperlinks.len()
            && sa
                .hyperlinks
                .iter()
                .zip(sb.hyperlinks.iter())
                .all(|(ha, hb)| {
                    ha.range == hb.range
                        && ha.target == hb.target
                        && ha.location_fragment == hb.location_fragment
                        && ha.display == hb.display
                        && ha.tooltip == hb.tooltip
                });
        if !hl_eq {
            push_mismatch(
                &mut report,
                opts,
                DiffDomain::Hyperlinks,
                format!("{}.hyperlinks", loc_prefix),
                format!("{:?}", sa.hyperlinks),
                format!("{:?}", sb.hyperlinks),
            );
        }

        if opts.compare_geometry {
            let mut all_row_keys = BTreeSet::new();
            for &r in sa.row_props.keys() {
                all_row_keys.insert(r);
            }
            for &r in sb.row_props.keys() {
                all_row_keys.insert(r);
            }
            for r in all_row_keys {
                let ha = sa.is_row_hidden(r);
                let hb = sb.is_row_hidden(r);
                let hta = sa.row_props.get(&r).and_then(|p| p.height);
                let htb = sb.row_props.get(&r).and_then(|p| p.height);
                let ht_eq = match (hta, htb) {
                    (None, None) => true,
                    (Some(x), Some(y)) => (x - y).abs() <= 1e-4,
                    _ => false,
                };
                if ha != hb || !ht_eq {
                    push_mismatch(
                        &mut report,
                        opts,
                        DiffDomain::RowGeometry,
                        format!("{}!row[{}]", sa.name, r),
                        format!("hidden={}, ht={:?}", ha, hta),
                        format!("hidden={}, ht={:?}", hb, htb),
                    );
                }
            }
        }

        let mut coords = BTreeSet::new();
        for (r, cells) in sa.iter_all_rows() {
            for (c, _) in cells {
                coords.insert((r, c));
            }
        }
        for (r, cells) in sb.iter_all_rows() {
            for (c, _) in cells {
                coords.insert((r, c));
            }
        }

        for (r, c) in coords {
            report.compared_cells += 1;
            let addr = CellAddr { row: r, col: c };
            let va = sa.get_value(addr);
            let vb = sb.get_value(addr);
            if !values_approx_equal(&va, &vb, opts.numeric_rel_tol) {
                push_mismatch(
                    &mut report,
                    opts,
                    DiffDomain::CellValues,
                    format!("{}!{}", sa.name, addr.to_a1()),
                    format!("{:?}", va),
                    format!("{:?}", vb),
                );
            }
            if opts.compare_formulas {
                let fa = normalize_formula_for_diff(
                    sa.get(addr).and_then(|cell| cell.raw_formula.as_deref()),
                );
                let fb = normalize_formula_for_diff(
                    sb.get(addr).and_then(|cell| cell.raw_formula.as_deref()),
                );
                if fa != fb {
                    push_mismatch(
                        &mut report,
                        opts,
                        DiffDomain::CellFormulas,
                        format!("{}!{}", sa.name, addr.to_a1()),
                        format!("{:?}", fa),
                        format!("{:?}", fb),
                    );
                }
            }
            if opts.compare_styles
                && !compare_resolved_cell_styles(sa, sb, &expected.styles, &actual.styles, addr)
            {
                push_mismatch(
                    &mut report,
                    opts,
                    DiffDomain::CellStyles,
                    format!("{}!{}", sa.name, addr.to_a1()),
                    "expected style".to_owned(),
                    "actual style differed".to_owned(),
                );
            }
        }
    }

    report
}

pub fn compare_xlsx_bytes(
    expected_xlsx: &[u8],
    actual_xlsx: &[u8],
    opts: &DiffOptions,
) -> Result<WorkbookDiffReport, OoxmlError> {
    let pkg_a = decode_xlsx(expected_xlsx)?;
    let pkg_b = decode_xlsx(actual_xlsx)?;
    Ok(compare_ooxml_packages(&pkg_a, &pkg_b, opts))
}
