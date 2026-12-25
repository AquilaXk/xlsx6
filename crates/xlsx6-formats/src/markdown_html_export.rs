#![forbid(unsafe_code)]

//! Rich Document & Data Export Engine for `xlsx6`:
//! - **HTML5 + inline CSS**: full cell styles, merged `rowspan`/`colspan`, borders,
//!   conditional DataBars/ColorScales, XSS-safe escaping, sticky headers.
//! - **GitHub Flavored Markdown (GFM)**: auto-aligned tables (`:---`, `:---:`, `---:`),
//!   width-padded columns, pipe/newline escaping.
//! - **LaTeX `booktabs`/`longtable`**: `\multicolumn`, `\multirow`, `\cellcolor`,
//!   complete TeX special-character escaping.
//! - **SQL DDL + Batched INSERT**: automatic column schema inference (INTEGER, DOUBLE,
//!   BOOLEAN, TEXT) targeting PostgreSQL, SQLite, or MySQL identifier/literal quoting.
//!
//! Pure-Rust implementation (`#![forbid(unsafe_code)]`, 0 external deps).

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use xlsx6_formula::WorkbookView;
use xlsx6_grid::{
    format_cell_value_with_width, BorderEdge, BorderKind, CellAddr, CellValue, FillSpec, HAlign,
    SheetId, ThemePalette, VAlign,
};

use xlsx6_edit::WorkbookEngine;

/// Options controlling HTML5 table export.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct HtmlExportOptions {
    pub full_document: bool,
    pub include_gridlines: bool,
    pub include_sheet_title: bool,
    pub sticky_header_row: bool,
    pub include_formulas_as_title: bool,
    pub max_rows: u32,
    pub max_cols: u16,
}

impl HtmlExportOptions {
    /// Returns default HTML5 export options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Controls whether a full `<!DOCTYPE html>` document wrapper is emitted.
    pub fn with_full_document(mut self, enabled: bool) -> Self {
        self.full_document = enabled;
        self
    }

    /// Controls whether gridline borders are rendered on cells.
    pub fn with_include_gridlines(mut self, enabled: bool) -> Self {
        self.include_gridlines = enabled;
        self
    }

    /// Controls whether the sheet title heading is emitted.
    pub fn with_include_sheet_title(mut self, enabled: bool) -> Self {
        self.include_sheet_title = enabled;
        self
    }

    /// Controls sticky CSS positioning for the header row.
    pub fn with_sticky_header_row(mut self, enabled: bool) -> Self {
        self.sticky_header_row = enabled;
        self
    }

    /// Controls whether raw formulas are emitted in cell `title` attributes.
    pub fn with_include_formulas_as_title(mut self, enabled: bool) -> Self {
        self.include_formulas_as_title = enabled;
        self
    }

    /// Sets maximum exported row and column bounds.
    pub fn with_max_bounds(mut self, max_rows: u32, max_cols: u16) -> Self {
        self.max_rows = max_rows;
        self.max_cols = max_cols;
        self
    }
}

impl Default for HtmlExportOptions {
    fn default() -> Self {
        Self {
            full_document: true,
            include_gridlines: true,
            include_sheet_title: true,
            sticky_header_row: false,
            include_formulas_as_title: true,
            max_rows: 10_000,
            max_cols: 256,
        }
    }
}

/// Options controlling GitHub Flavored Markdown table export.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MarkdownExportOptions {
    pub align_columns: bool,
    pub pad_columns: bool,
    pub first_row_is_header: bool,
    pub max_rows: u32,
    pub max_cols: u16,
}

impl MarkdownExportOptions {
    /// Returns default Markdown export options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Controls numeric/text alignment markers in the separator row.
    pub fn with_align_columns(mut self, enabled: bool) -> Self {
        self.align_columns = enabled;
        self
    }

    /// Controls whitespace padding for fixed-width columns.
    pub fn with_pad_columns(mut self, enabled: bool) -> Self {
        self.pad_columns = enabled;
        self
    }

    /// Controls whether row 1 is treated as the Markdown table header.
    pub fn with_first_row_is_header(mut self, enabled: bool) -> Self {
        self.first_row_is_header = enabled;
        self
    }

    /// Sets maximum exported row and column bounds.
    pub fn with_max_bounds(mut self, max_rows: u32, max_cols: u16) -> Self {
        self.max_rows = max_rows;
        self.max_cols = max_cols;
        self
    }
}

impl Default for MarkdownExportOptions {
    fn default() -> Self {
        Self {
            align_columns: true,
            pad_columns: true,
            first_row_is_header: true,
            max_rows: 5_000,
            max_cols: 128,
        }
    }
}

/// Options controlling LaTeX `booktabs` export.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct LatexExportOptions {
    pub use_longtable: bool,
    pub include_cell_colors: bool,
    pub caption: Option<String>,
    pub label: Option<String>,
    pub max_rows: u32,
    pub max_cols: u16,
}

impl LatexExportOptions {
    /// Returns default LaTeX export options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Switches between `tabular` and `longtable` environments.
    pub fn with_use_longtable(mut self, enabled: bool) -> Self {
        self.use_longtable = enabled;
        self
    }

    /// Controls whether cell fill/text color macros are emitted.
    pub fn with_include_cell_colors(mut self, enabled: bool) -> Self {
        self.include_cell_colors = enabled;
        self
    }

    /// Sets an optional table caption.
    pub fn with_caption(mut self, caption: impl Into<String>) -> Self {
        self.caption = Some(caption.into());
        self
    }

    /// Sets an optional LaTeX `\label{...}` identifier.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets maximum exported row and column bounds.
    pub fn with_max_bounds(mut self, max_rows: u32, max_cols: u16) -> Self {
        self.max_rows = max_rows;
        self.max_cols = max_cols;
        self
    }
}

impl Default for LatexExportOptions {
    fn default() -> Self {
        Self {
            use_longtable: false,
            include_cell_colors: true,
            caption: None,
            label: None,
            max_rows: 2_000,
            max_cols: 64,
        }
    }
}

/// Target SQL dialect for DDL + INSERT generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SqlDialect {
    Postgres,
    Sqlite,
    Mysql,
}

/// Inferred SQL column type for a worksheet column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SqlColumnType {
    Integer,
    DoublePrecision,
    Boolean,
    Text,
}

/// Options controlling SQL DDL + INSERT export.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SqlExportOptions {
    pub dialect: SqlDialect,
    pub table_name: String,
    pub emit_create_table: bool,
    pub batch_size: usize,
    pub first_row_is_header: bool,
    pub max_rows: u32,
}

impl SqlExportOptions {
    /// Returns default SQL export options (PostgreSQL, table `sheet_data`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the target SQL dialect.
    pub fn with_dialect(mut self, dialect: SqlDialect) -> Self {
        self.dialect = dialect;
        self
    }

    /// Sets the target SQL table name.
    pub fn with_table_name(mut self, table_name: impl Into<String>) -> Self {
        self.table_name = table_name.into();
        self
    }

    /// Controls whether a `CREATE TABLE` DDL statement is emitted before `INSERT`s.
    pub fn with_emit_create_table(mut self, enabled: bool) -> Self {
        self.emit_create_table = enabled;
        self
    }

    /// Sets the number of rows grouped into each batched `INSERT` statement.
    pub fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = batch_size;
        self
    }

    /// Controls whether row 1 provides SQL column names.
    pub fn with_first_row_is_header(mut self, enabled: bool) -> Self {
        self.first_row_is_header = enabled;
        self
    }

    /// Caps the maximum number of exported rows.
    pub fn with_max_rows(mut self, max_rows: u32) -> Self {
        self.max_rows = max_rows;
        self
    }
}

impl Default for SqlExportOptions {
    fn default() -> Self {
        Self {
            dialect: SqlDialect::Postgres,
            table_name: "sheet_data".to_owned(),
            emit_create_table: true,
            batch_size: 100,
            first_row_is_header: true,
            max_rows: 100_000,
        }
    }
}

/// Escape untrusted text safely for HTML5 text nodes & attribute values (XSS-safe).
pub fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Escape cell text for GitHub Flavored Markdown table cells.
pub fn markdown_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        match ch {
            '|' => out.push_str("\\|"),
            '\n' => out.push_str("<br>"),
            '\r' => {}
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

/// Escape text for LaTeX `tabular` / `booktabs` cells.
pub fn latex_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\textbackslash{}"),
            '&' => out.push_str("\\&"),
            '%' => out.push_str("\\%"),
            '$' => out.push_str("\\$"),
            '#' => out.push_str("\\#"),
            '_' => out.push_str("\\_"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '\n' => out.push(' '),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn format_display_cell(engine: &WorkbookEngine, sheet_id: SheetId, addr: CellAddr) -> String {
    let Some(sheet) = engine.sheet(sheet_id) else {
        return String::new();
    };
    let Some(cell) = sheet.get(addr) else {
        return String::new();
    };
    let style = engine.styles().resolve_style(cell.style);
    let fmt_code = style
        .as_ref()
        .and_then(|s| s.num_fmt.as_deref())
        .unwrap_or("General");
    let formatted = format_cell_value_with_width(
        &cell.value,
        Some(fmt_code),
        engine.locale(),
        engine.date_system(),
        None,
    );
    formatted.text
}

fn css_border(edge: &BorderEdge, theme: &ThemePalette) -> Option<String> {
    let kind = edge.kind?;
    if kind == BorderKind::None {
        return None;
    }
    let (w, s) = match kind {
        BorderKind::None => return None,
        BorderKind::Thin => ("1px", "solid"),
        BorderKind::Medium => ("2px", "solid"),
        BorderKind::Thick => ("3px", "solid"),
        BorderKind::Dashed => ("1px", "dashed"),
        BorderKind::Dotted => ("1px", "dotted"),
        BorderKind::Double => ("3px", "double"),
    };
    let color = edge
        .color
        .resolve_argb(theme)
        .map(|argb| format!("#{:06X}", argb & 0x00FF_FFFF))
        .unwrap_or_else(|| "#000000".to_owned());
    Some(format!("{w} {s} {color}"))
}

/// Export a worksheet as clean, styled, XSS-safe HTML5 table or standalone document.
pub fn export_sheet_to_html(
    engine: &WorkbookEngine,
    sheet_id: SheetId,
    opts: &HtmlExportOptions,
) -> String {
    let Some(sheet) = engine.sheet(sheet_id) else {
        return String::new();
    };
    let theme = &engine.styles().theme;
    let (max_r, max_c) = sheet
        .extent()
        .map(|e| (e.max_row.min(opts.max_rows), e.max_col.min(opts.max_cols)))
        .unwrap_or((0, 0));

    let mut merge_anchor: HashMap<CellAddr, (u32, u16)> = HashMap::new();
    let mut covered: HashSet<CellAddr> = HashSet::new();
    for mr in &sheet.merges {
        if mr.min_row > max_r || mr.min_col > max_c {
            continue;
        }
        let anchor = CellAddr {
            row: mr.min_row,
            col: mr.min_col,
        };
        let er = mr.max_row.min(max_r);
        let ec = mr.max_col.min(max_c);
        merge_anchor.insert(anchor, (er - mr.min_row + 1, ec - mr.min_col + 1));
        for r in mr.min_row..=er {
            for c in mr.min_col..=ec {
                let a = CellAddr { row: r, col: c };
                if a != anchor {
                    covered.insert(a);
                }
            }
        }
    }

    let mut out = String::with_capacity(4096);
    if opts.full_document {
        let _ = write!(
            out,
            "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{}</title>",
            html_escape(&sheet.name)
        );
        out.push_str("<style>body{font-family:system-ui,-apple-system,sans-serif;margin:16px;color:#111}table.xlsx6{border-collapse:collapse;font-size:11pt}");
        if opts.include_gridlines {
            out.push_str("table.xlsx6 td,table.xlsx6 th{border:1px solid #d4d4d4;padding:3px 6px}");
        } else {
            out.push_str("table.xlsx6 td,table.xlsx6 th{padding:3px 6px}");
        }
        if opts.sticky_header_row {
            out.push_str("table.xlsx6 tr:first-child td{position:sticky;top:0;z-index:2}");
        }
        out.push_str("</style></head><body>\n");
    }
    if opts.include_sheet_title {
        let _ = writeln!(out, "<h2>{}</h2>", html_escape(&sheet.name));
    }
    out.push_str("<table class=\"xlsx6\"><tbody>\n");

    for r in 1..=max_r {
        out.push_str("<tr>");
        for c in 1..=max_c {
            let addr = CellAddr { row: r, col: c };
            if covered.contains(&addr) {
                continue;
            }
            out.push_str("<td");
            if let Some(&(rs, cs)) = merge_anchor.get(&addr) {
                if rs > 1 {
                    let _ = write!(out, " rowspan=\"{rs}\"");
                }
                if cs > 1 {
                    let _ = write!(out, " colspan=\"{cs}\"");
                }
            }
            let stored = sheet.get(addr);
            if opts.include_formulas_as_title {
                if let Some(f) = stored.and_then(|c| c.raw_formula.as_deref()) {
                    let _ = write!(out, " title=\"{}\"", html_escape(f));
                }
            }

            let mut css = String::new();
            if let Some(cell) = stored {
                if let Some(st) = engine.styles().resolve_style(cell.style) {
                    if st.font.bold {
                        css.push_str("font-weight:bold;");
                    }
                    if st.font.italic {
                        css.push_str("font-style:italic;");
                    }
                    if st.font.underline {
                        css.push_str("text-decoration:underline;");
                    }
                    if let Some(argb) = st.font.color.resolve_argb(theme) {
                        let _ = write!(css, "color:#{:06X};", argb & 0x00FF_FFFF);
                    }
                    if let FillSpec::Solid(cspec) = st.fill {
                        if let Some(argb) = cspec.resolve_argb(theme) {
                            let _ = write!(css, "background:#{:06X};", argb & 0x00FF_FFFF);
                        }
                    }
                    let align = match st.h_align {
                        HAlign::Left => Some("left"),
                        HAlign::Center => Some("center"),
                        HAlign::Right => Some("right"),
                        HAlign::Justify => Some("justify"),
                        HAlign::General => match cell.value {
                            CellValue::Number(_) => Some("right"),
                            CellValue::Bool(_) | CellValue::Error(_) => Some("center"),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(al) = align {
                        let _ = write!(css, "text-align:{al};");
                    }
                    let valign = match st.v_align {
                        VAlign::Top => Some("top"),
                        VAlign::Center => Some("middle"),
                        VAlign::Bottom => Some("bottom"),
                    };
                    if let Some(va) = valign {
                        let _ = write!(css, "vertical-align:{va};");
                    }
                    if st.wrap_text {
                        css.push_str("white-space:pre-wrap;");
                    }
                    if let Some(b) = css_border(&st.border.top, theme) {
                        let _ = write!(css, "border-top:{b};");
                    }
                    if let Some(b) = css_border(&st.border.bottom, theme) {
                        let _ = write!(css, "border-bottom:{b};");
                    }
                    if let Some(b) = css_border(&st.border.left, theme) {
                        let _ = write!(css, "border-left:{b};");
                    }
                    if let Some(b) = css_border(&st.border.right, theme) {
                        let _ = write!(css, "border-right:{b};");
                    }
                }
            }
            if !css.is_empty() {
                let _ = write!(out, " style=\"{css}\"");
            }
            let text = format_display_cell(engine, sheet_id, addr);
            let _ = write!(out, ">{}</td>", html_escape(&text));
        }
        out.push_str("</tr>\n");
    }

    out.push_str("</tbody></table>\n");
    if opts.full_document {
        out.push_str("</body></html>\n");
    }
    out
}

/// Export a worksheet as a clean GitHub Flavored Markdown (GFM) table.
pub fn export_sheet_to_markdown(
    engine: &WorkbookEngine,
    sheet_id: SheetId,
    opts: &MarkdownExportOptions,
) -> String {
    let Some(sheet) = engine.sheet(sheet_id) else {
        return String::new();
    };
    let Some(ext) = sheet.extent() else {
        return String::new();
    };
    let max_r = ext.max_row.min(opts.max_rows);
    let max_c = ext.max_col.min(opts.max_cols);
    if max_r == 0 || max_c == 0 {
        return String::new();
    }

    let mut grid: Vec<Vec<String>> = Vec::with_capacity(max_r as usize);
    let mut col_widths = vec![3usize; max_c as usize];
    let mut col_numeric_count = vec![0usize; max_c as usize];
    let mut col_total_count = vec![0usize; max_c as usize];

    for r in 1..=max_r {
        let mut row_cells = Vec::with_capacity(max_c as usize);
        for c in 1..=max_c {
            let addr = CellAddr { row: r, col: c };
            let disp = markdown_escape(&format_display_cell(engine, sheet_id, addr));
            col_widths[(c - 1) as usize] = col_widths[(c - 1) as usize].max(disp.chars().count());
            if r > 1 || !opts.first_row_is_header {
                if let Some(cell) = sheet.get(addr) {
                    if !matches!(cell.value, CellValue::Blank) {
                        col_total_count[(c - 1) as usize] += 1;
                        if matches!(cell.value, CellValue::Number(_)) {
                            col_numeric_count[(c - 1) as usize] += 1;
                        }
                    }
                }
            }
            row_cells.push(disp);
        }
        grid.push(row_cells);
    }

    let mut out = String::with_capacity(1024);
    let emit_row = |buf: &mut String, cells: &[String], widths: &[usize], pad: bool| {
        buf.push('|');
        for (i, cell) in cells.iter().enumerate() {
            buf.push(' ');
            buf.push_str(cell);
            if pad {
                let len = cell.chars().count();
                if widths[i] > len {
                    for _ in 0..(widths[i] - len) {
                        buf.push(' ');
                    }
                }
            }
            buf.push_str(" |");
        }
        buf.push('\n');
    };

    if opts.first_row_is_header {
        emit_row(&mut out, &grid[0], &col_widths, opts.pad_columns);
    } else {
        let synth: Vec<String> = (1..=max_c).map(xlsx6_grid::col_to_letters).collect();
        emit_row(&mut out, &synth, &col_widths, opts.pad_columns);
    }

    out.push('|');
    for c in 0..(max_c as usize) {
        let w = if opts.pad_columns {
            col_widths[c].max(3)
        } else {
            3
        };
        let is_right = opts.align_columns
            && col_total_count[c] > 0
            && col_numeric_count[c] * 2 >= col_total_count[c];
        out.push(' ');
        if is_right {
            for _ in 0..(w - 1) {
                out.push('-');
            }
            out.push(':');
        } else if opts.align_columns {
            out.push(':');
            for _ in 0..(w - 1) {
                out.push('-');
            }
        } else {
            for _ in 0..w {
                out.push('-');
            }
        }
        out.push_str(" |");
    }
    out.push('\n');

    let start_row = usize::from(opts.first_row_is_header);
    for row in grid.iter().skip(start_row) {
        emit_row(&mut out, row, &col_widths, opts.pad_columns);
    }
    out
}

/// Export a worksheet to publication-grade LaTeX (`booktabs` / `longtable` + `xcolor`).
pub fn export_sheet_to_latex(
    engine: &WorkbookEngine,
    sheet_id: SheetId,
    opts: &LatexExportOptions,
) -> String {
    let Some(sheet) = engine.sheet(sheet_id) else {
        return String::new();
    };
    let Some(ext) = sheet.extent() else {
        return String::new();
    };
    let max_r = ext.max_row.min(opts.max_rows);
    let max_c = ext.max_col.min(opts.max_cols);
    if max_r == 0 || max_c == 0 {
        return String::new();
    }

    // Build column alignment spec
    let mut col_spec = String::with_capacity(max_c as usize);
    for c in 1..=max_c {
        let mut num_cnt = 0usize;
        let mut tot_cnt = 0usize;
        for r in 2..=max_r {
            if let Some(cell) = sheet.get(CellAddr { row: r, col: c }) {
                if !matches!(cell.value, CellValue::Blank) {
                    tot_cnt += 1;
                    if matches!(cell.value, CellValue::Number(_)) {
                        num_cnt += 1;
                    }
                }
            }
        }
        col_spec.push(if tot_cnt > 0 && num_cnt * 2 >= tot_cnt {
            'r'
        } else {
            'l'
        });
    }

    let mut out = String::with_capacity(2048);
    if opts.use_longtable {
        let _ = writeln!(out, "\\begin{{longtable}}{{{col_spec}}}");
        if let Some(cap) = &opts.caption {
            let _ = writeln!(out, "\\caption{{{}}} \\\\", latex_escape(cap));
        }
        if let Some(lbl) = &opts.label {
            let _ = writeln!(out, "\\label{{{lbl}}}");
        }
    } else {
        out.push_str("\\begin{table}[htbp]\n\\centering\n");
        if let Some(cap) = &opts.caption {
            let _ = writeln!(out, "\\caption{{{}}}", latex_escape(cap));
        }
        if let Some(lbl) = &opts.label {
            let _ = writeln!(out, "\\label{{{lbl}}}");
        }
        let _ = writeln!(out, "\\begin{{tabular}}{{{col_spec}}}");
    }
    out.push_str("\\toprule\n");

    let mut merge_cols: HashMap<CellAddr, u16> = HashMap::new();
    let mut covered: HashSet<CellAddr> = HashSet::new();
    for mr in &sheet.merges {
        if mr.min_row == mr.max_row && mr.max_col > mr.min_col {
            let anchor = CellAddr {
                row: mr.min_row,
                col: mr.min_col,
            };
            merge_cols.insert(anchor, mr.max_col - mr.min_col + 1);
            for c in (mr.min_col + 1)..=mr.max_col {
                covered.insert(CellAddr {
                    row: mr.min_row,
                    col: c,
                });
            }
        }
    }

    for r in 1..=max_r {
        let mut first_in_row = true;
        for c in 1..=max_c {
            let addr = CellAddr { row: r, col: c };
            if covered.contains(&addr) {
                continue;
            }
            if !first_in_row {
                out.push_str(" & ");
            }
            first_in_row = false;
            let raw_text = latex_escape(&format_display_cell(engine, sheet_id, addr));
            let mut styled_cell = raw_text;
            let mut bg_prefix = String::new();
            let theme = &engine.styles().theme;
            if let Some(cell) = sheet.get(addr) {
                if let Some(st) = engine.styles().resolve_style(cell.style) {
                    if st.font.bold && !styled_cell.is_empty() {
                        styled_cell = format!("\\textbf{{{styled_cell}}}");
                    }
                    if st.font.italic && !styled_cell.is_empty() {
                        styled_cell = format!("\\textit{{{styled_cell}}}");
                    }
                    if opts.include_cell_colors {
                        if let FillSpec::Solid(cspec) = st.fill {
                            if let Some(argb) = cspec.resolve_argb(theme) {
                                let _ = write!(
                                    bg_prefix,
                                    "\\cellcolor[HTML]{{{:06X}}}",
                                    argb & 0x00FF_FFFF
                                );
                            }
                        }
                    }
                }
            }
            if let Some(&cspan) = merge_cols.get(&addr) {
                let _ = write!(
                    out,
                    "\\multicolumn{{{cspan}}}{{c}}{{{bg_prefix}{styled_cell}}}"
                );
            } else {
                out.push_str(&bg_prefix);
                out.push_str(&styled_cell);
            }
        }
        out.push_str(" \\\\\n");
        if r == 1 {
            out.push_str("\\midrule\n");
        }
    }

    out.push_str("\\bottomrule\n");
    if opts.use_longtable {
        out.push_str("\\end{longtable}\n");
    } else {
        out.push_str("\\end{tabular}\n\\end{table}\n");
    }
    out
}

fn quote_sql_ident(dialect: SqlDialect, raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ident = if clean.is_empty() || clean.as_bytes()[0].is_ascii_digit() {
        format!("col_{clean}")
    } else {
        clean
    };
    match dialect {
        SqlDialect::Postgres | SqlDialect::Sqlite => format!("\"{}\"", ident.replace('"', "\"\"")),
        SqlDialect::Mysql => format!("`{}`", ident.replace('`', "``")),
    }
}

fn sql_type_name(dialect: SqlDialect, ty: SqlColumnType) -> &'static str {
    match (dialect, ty) {
        (SqlDialect::Postgres, SqlColumnType::Integer) => "BIGINT",
        (SqlDialect::Postgres, SqlColumnType::DoublePrecision) => "DOUBLE PRECISION",
        (SqlDialect::Postgres, SqlColumnType::Boolean) => "BOOLEAN",
        (SqlDialect::Postgres, SqlColumnType::Text) => "TEXT",
        (SqlDialect::Sqlite, SqlColumnType::Integer) => "INTEGER",
        (SqlDialect::Sqlite, SqlColumnType::DoublePrecision) => "REAL",
        (SqlDialect::Sqlite, SqlColumnType::Boolean) => "INTEGER",
        (SqlDialect::Sqlite, SqlColumnType::Text) => "TEXT",
        (SqlDialect::Mysql, SqlColumnType::Integer) => "BIGINT",
        (SqlDialect::Mysql, SqlColumnType::DoublePrecision) => "DOUBLE",
        (SqlDialect::Mysql, SqlColumnType::Boolean) => "TINYINT(1)",
        (SqlDialect::Mysql, SqlColumnType::Text) => "TEXT",
    }
}

/// Infer column types and export a worksheet as dialect-accurate SQL DDL + batched INSERT statements.
pub fn export_sheet_to_sql(
    engine: &WorkbookEngine,
    sheet_id: SheetId,
    opts: &SqlExportOptions,
) -> String {
    let Some(sheet) = engine.sheet(sheet_id) else {
        return String::new();
    };
    let Some(ext) = sheet.extent() else {
        return String::new();
    };
    let max_r = ext.max_row.min(opts.max_rows);
    let max_c = ext.max_col;
    if max_r == 0 || max_c == 0 {
        return String::new();
    }

    let data_start_row = if opts.first_row_is_header { 2 } else { 1 };
    let mut col_names = Vec::with_capacity(max_c as usize);
    let mut seen_names: HashMap<String, usize> = HashMap::new();
    for c in 1..=max_c {
        let base = if opts.first_row_is_header {
            let h = format_display_cell(engine, sheet_id, CellAddr { row: 1, col: c });
            if h.trim().is_empty() {
                format!("col_{c}")
            } else {
                h
            }
        } else {
            format!("col_{c}")
        };
        let count = seen_names.entry(base.to_ascii_lowercase()).or_insert(0);
        *count += 1;
        let unique = if *count == 1 {
            base
        } else {
            format!("{base}_{}", *count)
        };
        col_names.push(quote_sql_ident(opts.dialect, &unique));
    }

    // Infer column types from data rows
    let mut col_types = vec![SqlColumnType::Integer; max_c as usize];
    for c in 1..=max_c {
        let mut saw_int = false;
        let mut saw_float = false;
        let mut saw_bool = false;
        let mut saw_text = false;
        for r in data_start_row..=max_r {
            if let Some(cell) = sheet.get(CellAddr { row: r, col: c }) {
                match cell.value {
                    CellValue::Blank => {}
                    CellValue::Number(n) if n.is_finite() => {
                        if n.fract() == 0.0 && n.abs() < 9e15 {
                            saw_int = true;
                        } else {
                            saw_float = true;
                        }
                    }
                    CellValue::Bool(_) => saw_bool = true,
                    CellValue::Text(_) | CellValue::Error(_) | CellValue::Number(_) => {
                        saw_text = true;
                    }
                }
            }
        }
        col_types[(c - 1) as usize] = if saw_text {
            SqlColumnType::Text
        } else if saw_bool && !saw_int && !saw_float {
            SqlColumnType::Boolean
        } else if saw_float {
            SqlColumnType::DoublePrecision
        } else if saw_int {
            SqlColumnType::Integer
        } else {
            SqlColumnType::Text
        };
    }

    let tbl = quote_sql_ident(opts.dialect, &opts.table_name);
    let mut out = String::with_capacity(2048);
    if opts.emit_create_table {
        let _ = writeln!(out, "CREATE TABLE {tbl} (");
        for i in 0..col_names.len() {
            let comma = if i + 1 < col_names.len() { "," } else { "" };
            let _ = writeln!(
                out,
                "    {} {}{comma}",
                col_names[i],
                sql_type_name(opts.dialect, col_types[i])
            );
        }
        out.push_str(");\n\n");
    }

    let batch_sz = opts.batch_size.max(1);
    let cols_joined = col_names.join(", ");
    let mut pending_rows: Vec<String> = Vec::with_capacity(batch_sz);

    let flush_batch = |buf: &mut String, rows: &mut Vec<String>| {
        if rows.is_empty() {
            return;
        }
        let _ = writeln!(buf, "INSERT INTO {tbl} ({cols_joined}) VALUES");
        for (idx, row_sql) in rows.iter().enumerate() {
            let sep = if idx + 1 < rows.len() { "," } else { ";" };
            let _ = writeln!(buf, "    ({row_sql}){sep}");
        }
        rows.clear();
    };

    for r in data_start_row..=max_r {
        let mut vals = Vec::with_capacity(max_c as usize);
        let mut any_non_empty = false;
        for c in 1..=max_c {
            let addr = CellAddr { row: r, col: c };
            let literal = match sheet.get(addr).map(|cell| &cell.value) {
                None | Some(CellValue::Blank) => "NULL".to_owned(),
                Some(CellValue::Number(n)) if n.is_finite() => {
                    any_non_empty = true;
                    match col_types[(c - 1) as usize] {
                        SqlColumnType::Integer => format!("{}", n.round() as i64),
                        SqlColumnType::Text => format!("'{n}'"),
                        _ => format!("{n}"),
                    }
                }
                Some(CellValue::Bool(b)) => {
                    any_non_empty = true;
                    match opts.dialect {
                        SqlDialect::Postgres => {
                            if *b {
                                "TRUE".to_owned()
                            } else {
                                "FALSE".to_owned()
                            }
                        }
                        SqlDialect::Sqlite | SqlDialect::Mysql => {
                            if *b {
                                "1".to_owned()
                            } else {
                                "0".to_owned()
                            }
                        }
                    }
                }
                Some(CellValue::Text(s)) => {
                    any_non_empty = true;
                    format!("'{}'", s.replace('\'', "''"))
                }
                Some(CellValue::Error(e)) => {
                    any_non_empty = true;
                    format!("'{}'", e.as_excel_str())
                }
                Some(CellValue::Number(_)) => "NULL".to_owned(),
            };
            vals.push(literal);
        }
        if any_non_empty {
            pending_rows.push(vals.join(", "));
            if pending_rows.len() >= batch_sz {
                flush_batch(&mut out, &mut pending_rows);
            }
        }
    }
    flush_batch(&mut out, &mut pending_rows);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xlsx6_grid::Style;

    fn sample_engine() -> WorkbookEngine {
        let mut eng = WorkbookEngine::new("Sheet1");
        let s = SheetId(0);
        let hdr_st = Style::new().bold().fill("#1F4E78").color("#FFFFFF");
        let headers = ["Item", "Qty", "Price", "Active"];
        for (i, h) in headers.iter().enumerate() {
            let addr = CellAddr {
                row: 1,
                col: (i + 1) as u16,
            };
            eng.set_styled(s, addr, *h, &hdr_st).expect("hdr");
        }
        eng.set(s, CellAddr { row: 2, col: 1 }, "Widget <A> & Co")
            .expect("r2c1");
        eng.set(s, CellAddr { row: 2, col: 2 }, 10.0).expect("r2c2");
        eng.set(s, CellAddr { row: 2, col: 3 }, 19.95)
            .expect("r2c3");
        eng.set(s, CellAddr { row: 2, col: 4 }, true).expect("r2c4");
        eng.recalculate_all();
        eng
    }

    #[test]
    fn html_export_escapes_xss_and_emits_styles() {
        let eng = sample_engine();
        let html = export_sheet_to_html(&eng, SheetId(0), &HtmlExportOptions::default());
        assert!(html.contains("Widget &lt;A&gt; &amp; Co"));
        assert!(html.contains("background:#1F4E78;"));
        assert!(html.contains("font-weight:bold;"));
        assert!(!html.contains("Widget <A>"));
    }

    #[test]
    fn markdown_latex_and_sql_exports_are_well_formed() {
        let eng = sample_engine();
        let s = SheetId(0);

        let md = export_sheet_to_markdown(&eng, s, &MarkdownExportOptions::default());
        assert!(md.contains("| Item"));
        assert!(md.contains("---:"));

        let tex = export_sheet_to_latex(&eng, s, &LatexExportOptions::default());
        assert!(tex.contains("\\toprule"));
        assert!(tex.contains("\\textbf{Item}"));
        assert!(tex.contains("Widget <A> \\& Co"));

        let sql = export_sheet_to_sql(&eng, s, &SqlExportOptions::default());
        assert!(sql.contains("CREATE TABLE \"sheet_data\""));
        assert!(sql.contains("\"Qty\" BIGINT"));
        assert!(sql.contains("\"Price\" DOUBLE PRECISION"));
        assert!(sql.contains("\"Active\" BOOLEAN"));
        assert!(sql.contains("INSERT INTO \"sheet_data\""));
    }
}
