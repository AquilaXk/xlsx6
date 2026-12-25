#![forbid(unsafe_code)]

//! Comprehensive integration tests for `xlsx6_formats::markdown_html_export`:
//! exercises every fluent option builder, dialect, escaping rule, style branch,
//! merged-cell span, and truncation boundary across HTML5, Markdown, LaTeX, and SQL exports.

use xlsx6_edit::{Formula, WorkbookEngine};
use xlsx6_formats::{
    export_sheet_to_html, export_sheet_to_latex, export_sheet_to_markdown, export_sheet_to_sql,
    html_escape, latex_escape, markdown_escape, HtmlExportOptions, LatexExportOptions,
    MarkdownExportOptions, SqlDialect, SqlExportOptions,
};
use xlsx6_grid::{BorderKind, CellAddr, CellRect, HAlign, SheetId, Style, VAlign};

fn rich_export_workbook() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new("Q4 <Sales> & \"Ops\"");
    let s = SheetId(0);

    let header_style = Style::new()
        .bold()
        .italic()
        .underline()
        .color("#FFFFFF")
        .fill("#1F4E78")
        .align_h(HAlign::Center)
        .align_v(VAlign::Center)
        .wrap()
        .border_all(BorderKind::Thin, "#333333");

    for (idx, title) in ["Item", "Qty", "Price", "Active", "Notes"]
        .iter()
        .enumerate()
    {
        wb.set_styled(
            s,
            CellAddr {
                row: 1,
                col: (idx + 1) as u16,
            },
            *title,
            &header_style,
        )
        .expect("set header");
    }

    let left_top_med = Style::new()
        .align_h(HAlign::Left)
        .align_v(VAlign::Top)
        .border_all(BorderKind::Medium, "#112233");
    let right_bot_thick = Style::new()
        .align_h(HAlign::Right)
        .align_v(VAlign::Bottom)
        .border_all(BorderKind::Thick, "#445566");
    let justify_dashed = Style::new()
        .align_h(HAlign::Justify)
        .border_all(BorderKind::Dashed, "#778899");
    let dotted_style = Style::new().border_all(BorderKind::Dotted, "#AABBCC");
    let double_style = Style::new()
        .fill("#FFF2CC")
        .border_all(BorderKind::Double, "#000000");

    wb.set_styled(s, "A2", "Widget <A> & 'Co' | \"1\"", &left_top_med)
        .expect("A2");
    wb.set_styled(s, "B2", 12.0, &right_bot_thick).expect("B2");
    wb.set_styled(s, "C2", 19.75, &justify_dashed).expect("C2");
    wb.set(s, "D2", true).expect("D2");
    wb.set_styled(s, "E2", "Line1\nLine2\\end", &dotted_style)
        .expect("E2");

    wb.set(s, "A3", "O'Brien 50% $9 #1_x {a}~^").expect("A3");
    wb.set(s, "B3", 8.0).expect("B3");
    wb.set(s, "C3", 42.5).expect("C3");
    wb.set(s, "D3", false).expect("D3");
    wb.set(s, "E3", Formula("=1/0")).expect("E3");

    wb.set_styled(s, "A4", "Total", &double_style).expect("A4");
    wb.set(s, "B4", Formula("=SUM(B2:B3)")).expect("B4");
    wb.set(s, "C4", Formula("=SUM(C2:C3)")).expect("C4");
    wb.set(s, "D4", true).expect("D4");
    wb.set(s, "E4", "Summary").expect("E4");

    // Add a 1x2 horizontal merge on row 5 (A5:B5) and a 2x2 merge outside tight bounds (D5:E6)
    wb.set_styled(s, "A5", "Merged Banner", &double_style)
        .expect("A5");
    wb.set(s, "D5", "Corner").expect("D5");
    wb.set(s, "E6", "Tail").expect("E6");
    let sheet_mut = wb.sheet_mut_by_id(s).expect("sheet");
    sheet_mut
        .merges
        .push(CellRect::from_a1_range("A5:B5").expect("A5:B5"));
    sheet_mut
        .merges
        .push(CellRect::from_a1_range("D5:E6").expect("D5:E6"));

    wb.recalculate_all();
    wb
}

#[test]
fn html_export_options_builder_controls_document_gridlines_title_sticky_formulas_and_bounds() {
    let wb = rich_export_workbook();
    let s = SheetId(0);

    // Full document with gridlines, title, sticky header, and formula titles
    let full_opts = HtmlExportOptions::new()
        .with_full_document(true)
        .with_include_gridlines(true)
        .with_include_sheet_title(true)
        .with_sticky_header_row(true)
        .with_include_formulas_as_title(true)
        .with_max_bounds(100, 20);
    let full_html = export_sheet_to_html(&wb, s, &full_opts);

    assert!(full_html.starts_with("<!DOCTYPE html>"));
    assert!(full_html.contains("</body></html>"));
    assert!(full_html.contains("<h2>Q4 &lt;Sales&gt; &amp; &quot;Ops&quot;</h2>"));
    assert!(full_html.contains("border:1px solid #d4d4d4"));
    assert!(full_html.contains("position:sticky;top:0;z-index:2"));
    assert!(full_html.contains("title=\"=SUM(B2:B3)\""));
    assert!(full_html.contains("Widget &lt;A&gt; &amp; &#39;Co&#39; | &quot;1&quot;"));
    assert!(full_html.contains("font-weight:bold;"));
    assert!(full_html.contains("font-style:italic;"));
    assert!(full_html.contains("text-decoration:underline;"));
    assert!(full_html.contains("white-space:pre-wrap;"));
    assert!(full_html.contains("border-top:1px solid #333333;"));
    assert!(full_html.contains("border-top:2px solid #112233;"));
    assert!(full_html.contains("border-top:3px solid #445566;"));
    assert!(full_html.contains("border-top:1px dashed #778899;"));
    assert!(full_html.contains("border-top:1px dotted #AABBCC;"));
    assert!(full_html.contains("border-top:3px double #000000;"));
    assert!(full_html.contains("colspan=\"2\""));
    assert!(full_html.contains("rowspan=\"2\""));
    assert!(full_html.contains("text-align:center;"));
    assert!(full_html.contains("text-align:left;"));
    assert!(full_html.contains("text-align:right;"));
    assert!(full_html.contains("text-align:justify;"));
    assert!(full_html.contains("vertical-align:top;"));
    assert!(full_html.contains("vertical-align:middle;"));
    assert!(full_html.contains("vertical-align:bottom;"));

    // Fragment mode: no DOCTYPE, no title, no sticky, no gridlines CSS, no formula titles, bounded 3x2
    let frag_opts = HtmlExportOptions::new()
        .with_full_document(false)
        .with_include_gridlines(false)
        .with_include_sheet_title(false)
        .with_sticky_header_row(false)
        .with_include_formulas_as_title(false)
        .with_max_bounds(3, 2);
    let frag_html = export_sheet_to_html(&wb, s, &frag_opts);

    assert!(!frag_html.contains("<!DOCTYPE html>"));
    assert!(!frag_html.contains("<h2>"));
    assert!(!frag_html.contains("position:sticky"));
    assert!(!frag_html.contains("title=\"=SUM"));
    assert!(frag_html.starts_with("<table class=\"xlsx6\"><tbody>\n"));
    assert!(frag_html.contains("Item"));
    assert!(frag_html.contains("Qty"));
    assert!(!frag_html.contains("Price"));
    assert!(!frag_html.contains("Merged Banner"));

    // Full doc without gridlines still omits border rule
    let no_grid_doc = HtmlExportOptions::new()
        .with_full_document(true)
        .with_include_gridlines(false)
        .with_include_sheet_title(false);
    let no_grid_html = export_sheet_to_html(&wb, s, &no_grid_doc);
    assert!(no_grid_html.contains("<!DOCTYPE html>"));
    assert!(!no_grid_html.contains("border:1px solid #d4d4d4"));

    // Missing sheet returns empty string
    assert!(export_sheet_to_html(&wb, SheetId(99), &full_opts).is_empty());
}

#[test]
fn markdown_export_options_builder_controls_alignment_padding_headers_and_bounds() {
    let wb = rich_export_workbook();
    let s = SheetId(0);

    // Aligned, padded, first row as header, bounded to 4 rows x 3 cols
    let opts_aligned = MarkdownExportOptions::new()
        .with_align_columns(true)
        .with_pad_columns(true)
        .with_first_row_is_header(true)
        .with_max_bounds(4, 3);
    let md_aligned = export_sheet_to_markdown(&wb, s, &opts_aligned);
    let lines: Vec<&str> = md_aligned.lines().collect();
    assert_eq!(lines.len(), 5, "header + separator + 3 data rows");
    assert!(lines[0].contains("| Item"));
    assert!(lines[1].contains(":---") && lines[1].contains("---:"));
    assert!(md_aligned.contains("\\|"));
    assert!(!md_aligned.contains("Merged Banner"));
    assert!(!md_aligned.contains("Active"));

    // Unaligned, unpadded, synthetic A/B/C headers (first_row_is_header = false)
    let opts_compact = MarkdownExportOptions::new()
        .with_align_columns(false)
        .with_pad_columns(false)
        .with_first_row_is_header(false)
        .with_max_bounds(2, 2);
    let md_compact = export_sheet_to_markdown(&wb, s, &opts_compact);
    let compact_lines: Vec<&str> = md_compact.lines().collect();
    assert_eq!(compact_lines.len(), 4, "synthetic header + sep + 2 rows");
    assert_eq!(compact_lines[0], "| A | B |");
    assert_eq!(compact_lines[1], "| --- | --- |");
    assert_eq!(compact_lines[2], "| Item | Qty |");

    // Zero bounds, empty sheet, and invalid sheet return empty strings
    let zero_opts = MarkdownExportOptions::new().with_max_bounds(0, 0);
    assert!(export_sheet_to_markdown(&wb, s, &zero_opts).is_empty());
    assert!(export_sheet_to_markdown(&wb, SheetId(99), &opts_aligned).is_empty());
    let empty_wb = WorkbookEngine::new("Empty");
    assert!(export_sheet_to_markdown(&empty_wb, SheetId(0), &opts_aligned).is_empty());
}

#[test]
fn latex_export_options_builder_controls_longtable_colors_caption_label_and_bounds() {
    let wb = rich_export_workbook();
    let s = SheetId(0);

    // Standard tabular environment with caption, label, and cell colors enabled
    let tab_opts = LatexExportOptions::new()
        .with_use_longtable(false)
        .with_include_cell_colors(true)
        .with_caption("Q4 Revenue & 100% Margin_Test")
        .with_label("tab:q4_revenue")
        .with_max_bounds(5, 3);
    let tex_tab = export_sheet_to_latex(&wb, s, &tab_opts);

    assert!(tex_tab.contains("\\begin{table}[htbp]"));
    assert!(tex_tab.contains("\\begin{tabular}{lrr}"));
    assert!(tex_tab.contains("\\caption{Q4 Revenue \\& 100\\% Margin\\_Test}"));
    assert!(tex_tab.contains("\\label{tab:q4_revenue}"));
    assert!(tex_tab.contains("\\cellcolor[HTML]{1F4E78}"));
    assert!(tex_tab.contains("\\textbf{Item}"));
    assert!(tex_tab.contains("\\textit{\\textbf{Item}}"));
    assert!(tex_tab.contains("\\multicolumn{2}{c}{\\cellcolor[HTML]{FFF2CC}Merged Banner}"));
    assert!(tex_tab.contains("\\end{tabular}\n\\end{table}\n"));

    // Longtable environment without cell colors and bounded to 3 rows x 2 cols
    let long_opts = LatexExportOptions::new()
        .with_use_longtable(true)
        .with_include_cell_colors(false)
        .with_caption("Long Sales Table")
        .with_label("tab:long_sales")
        .with_max_bounds(3, 2);
    let tex_long = export_sheet_to_latex(&wb, s, &long_opts);

    assert!(tex_long.contains("\\begin{longtable}{lr}"));
    assert!(tex_long.contains("\\caption{Long Sales Table} \\\\"));
    assert!(tex_long.contains("\\label{tab:long_sales}"));
    assert!(!tex_long.contains("\\cellcolor[HTML]"));
    assert!(tex_long.contains("\\end{longtable}\n"));
    assert!(!tex_long.contains("Merged Banner"));

    // Zero bounds, empty sheet, and invalid sheet return empty strings
    let zero_opts = LatexExportOptions::new().with_max_bounds(0, 0);
    assert!(export_sheet_to_latex(&wb, s, &zero_opts).is_empty());
    assert!(export_sheet_to_latex(&wb, SheetId(99), &tab_opts).is_empty());
    let empty_wb = WorkbookEngine::new("Empty");
    assert!(export_sheet_to_latex(&empty_wb, SheetId(0), &tab_opts).is_empty());
}

#[test]
fn sql_export_options_builder_covers_all_dialects_ddl_batching_headers_and_row_caps() {
    let mut wb = WorkbookEngine::new("Orders");
    let s = SheetId(0);

    // Headers with duplicate name, blank header, and leading-digit name
    wb.set(s, "A1", "Name").expect("A1");
    wb.set(s, "B1", "Qty").expect("B1");
    wb.set(s, "C1", "Price").expect("C1");
    wb.set(s, "D1", "Active").expect("D1");
    wb.set(s, "E1", "Name").expect("E1"); // duplicate header -> Name_2
    wb.set(s, "F1", "2026-Notes").expect("F1"); // leading digit + hyphen -> col_2026_Notes

    // Row 2
    wb.set(s, "A2", "O'Brien").expect("A2");
    wb.set(s, "B2", 5.0).expect("B2");
    wb.set(s, "C2", 12.5).expect("C2");
    wb.set(s, "D2", true).expect("D2");
    wb.set(s, "E2", Formula("=NA()")).expect("E2");
    wb.set(s, "F2", 100.0).expect("F2");

    // Row 3
    wb.set(s, "A3", "Alpha").expect("A3");
    wb.set(s, "B3", 9.0).expect("B3");
    wb.set(s, "C3", 4.0).expect("C3");
    wb.set(s, "D3", false).expect("D3");
    wb.set(s, "E3", "err-col-text").expect("E3");
    // F3 intentionally blank -> NULL

    // Row 4
    wb.set(s, "A4", "Beta").expect("A4");
    wb.set(s, "B4", 3.0).expect("B4");
    wb.set(s, "C4", 7.25).expect("C4");
    wb.set(s, "D4", true).expect("D4");
    wb.set(s, "E4", 1.5).expect("E4"); // numeric inside text-inferred column -> quoted '1.5'
    wb.set(s, "F4", 200.0).expect("F4");

    wb.recalculate_all();

    // 1. PostgreSQL: DDL enabled, batch_size = 2 -> two INSERT statements for 3 data rows
    let pg_opts = SqlExportOptions::new()
        .with_dialect(SqlDialect::Postgres)
        .with_table_name("sales_orders")
        .with_emit_create_table(true)
        .with_batch_size(2)
        .with_first_row_is_header(true)
        .with_max_rows(10);
    let pg_sql = export_sheet_to_sql(&wb, s, &pg_opts);
    assert!(pg_sql.contains("CREATE TABLE \"sales_orders\""));
    assert!(pg_sql.contains("\"Name\" TEXT"));
    assert!(pg_sql.contains("\"Qty\" BIGINT"));
    assert!(pg_sql.contains("\"Price\" DOUBLE PRECISION"));
    assert!(pg_sql.contains("\"Active\" BOOLEAN"));
    assert!(pg_sql.contains("\"Name_2\" TEXT"));
    assert!(pg_sql.contains("\"col_2026_Notes\" BIGINT"));
    assert!(pg_sql.contains("'O''Brien'"));
    assert!(pg_sql.contains("TRUE"));
    assert!(pg_sql.contains("FALSE"));
    assert!(pg_sql.contains("'#N/A'"));
    assert!(pg_sql.contains("'1.5'"));
    assert!(pg_sql.contains("NULL"));
    assert_eq!(pg_sql.matches("INSERT INTO \"sales_orders\"").count(), 2);

    // 2. SQLite: DDL enabled, batch_size = 1, max_rows = 3 (header + 2 data rows)
    let sqlite_opts = SqlExportOptions::new()
        .with_dialect(SqlDialect::Sqlite)
        .with_table_name("99_items")
        .with_emit_create_table(true)
        .with_batch_size(1)
        .with_first_row_is_header(true)
        .with_max_rows(3);
    let sqlite_sql = export_sheet_to_sql(&wb, s, &sqlite_opts);
    assert!(sqlite_sql.contains("CREATE TABLE \"col_99_items\""));
    assert!(sqlite_sql.contains("\"Qty\" INTEGER"));
    assert!(sqlite_sql.contains("\"Price\" REAL"));
    assert!(sqlite_sql.contains("\"Active\" INTEGER"));
    assert_eq!(
        sqlite_sql.matches("INSERT INTO \"col_99_items\"").count(),
        2
    );
    assert!(!sqlite_sql.contains("Beta"));

    // 3. MySQL: DDL omitted, first_row_is_header = false, batch_size = 0 (clamped to 1)
    let mysql_opts = SqlExportOptions::new()
        .with_dialect(SqlDialect::Mysql)
        .with_table_name("orders_mysql")
        .with_emit_create_table(false)
        .with_batch_size(0)
        .with_first_row_is_header(false)
        .with_max_rows(2);
    let mysql_sql = export_sheet_to_sql(&wb, s, &mysql_opts);
    assert!(!mysql_sql.contains("CREATE TABLE"));
    assert!(mysql_sql.contains("INSERT INTO `orders_mysql` (`col_1`, `col_2`"));
    assert_eq!(mysql_sql.matches("INSERT INTO `orders_mysql`").count(), 2);

    // 4. MySQL with DDL enabled verifies BIGINT / DOUBLE / TINYINT(1) / TEXT
    let mysql_ddl = export_sheet_to_sql(
        &wb,
        s,
        &SqlExportOptions::new()
            .with_dialect(SqlDialect::Mysql)
            .with_table_name("mysql_ddl")
            .with_emit_create_table(true),
    );
    assert!(mysql_ddl.contains("CREATE TABLE `mysql_ddl`"));
    assert!(mysql_ddl.contains("`Qty` BIGINT"));
    assert!(mysql_ddl.contains("`Price` DOUBLE"));
    assert!(mysql_ddl.contains("`Active` TINYINT(1)"));
    assert!(mysql_ddl.contains("`Name` TEXT"));

    // Zero max_rows, empty sheet, and invalid sheet return empty strings
    assert!(export_sheet_to_sql(&wb, s, &SqlExportOptions::new().with_max_rows(0)).is_empty());
    assert!(export_sheet_to_sql(&wb, SheetId(99), &pg_opts).is_empty());
    let empty_wb = WorkbookEngine::new("Empty");
    assert!(export_sheet_to_sql(&empty_wb, SheetId(0), &pg_opts).is_empty());
}

#[test]
fn escape_helpers_cover_all_special_characters() {
    assert_eq!(
        html_escape("a&b<c>d\"e'f"),
        "a&amp;b&lt;c&gt;d&quot;e&#39;f"
    );
    assert_eq!(markdown_escape("a|b\r\nc\\d"), "a\\|b<br>c\\\\d");
    assert_eq!(
        latex_escape("\\&%$#_{}~^\r\n"),
        "\\textbackslash{}\\&\\%\\$\\#\\_\\{\\}\\textasciitilde{}\\textasciicircum{} "
    );
}
