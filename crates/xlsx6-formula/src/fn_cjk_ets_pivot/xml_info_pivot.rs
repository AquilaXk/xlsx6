use super::*;

// --- Pure-Rust FILTERXML (DOM + XPath subset) ---

#[derive(Debug, Clone)]
pub(super) struct DomNode {
    name: String,
    attrs: Vec<(String, String)>,
    text_chunks: Vec<String>,
    children: Vec<DomNode>,
}

impl DomNode {
    pub(super) fn full_text(&self) -> String {
        let mut out = String::new();
        for t in &self.text_chunks {
            out.push_str(t);
        }
        for c in &self.children {
            out.push_str(&c.full_text());
        }
        out
    }
}

pub(super) fn unescape_basic_xml(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub(super) fn parse_dom_xml(xml: &str) -> Result<DomNode, CalcError> {
    let trimmed_xml = xml.trim();
    let src = trimmed_xml.strip_prefix('\u{FEFF}').unwrap_or(trimmed_xml);
    let upper = src.to_ascii_uppercase();
    if upper.contains("<!DOCTYPE") || upper.contains("<!ENTITY") {
        return Err(CalcError::Blocked);
    }
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<DomNode> = vec![DomNode {
        name: "#document".to_owned(),
        attrs: Vec::new(),
        text_chunks: Vec::new(),
        children: Vec::new(),
    }];

    while i < bytes.len() {
        if stack.len() > 65 {
            return Err(CalcError::Value);
        }
        let lt_rel = match src[i..].find('<') {
            Some(pos) => pos,
            None => {
                let txt = unescape_basic_xml(&src[i..]);
                if !txt.is_empty() {
                    if let Some(top) = stack.last_mut() {
                        top.text_chunks.push(txt);
                    }
                }
                break;
            }
        };
        if lt_rel > 0 {
            let txt = unescape_basic_xml(&src[i..i + lt_rel]);
            if !txt.is_empty() {
                if let Some(top) = stack.last_mut() {
                    top.text_chunks.push(txt);
                }
            }
            i += lt_rel;
        }
        let after = &src[i + 1..];
        if after.starts_with('?') {
            let end = after.find("?>").ok_or(CalcError::Value)?;
            i += 1 + end + 2;
            continue;
        }
        if let Some(comment_body) = after.strip_prefix("!--") {
            let end = comment_body.find("-->").ok_or(CalcError::Value)?;
            i += 4 + end + 3;
            continue;
        }
        if let Some(cdata_body) = after.strip_prefix("![CDATA[") {
            let end = cdata_body.find("]]>").ok_or(CalcError::Value)?;
            if let Some(top) = stack.last_mut() {
                top.text_chunks.push(cdata_body[..end].to_owned());
            }
            i += 9 + end + 3;
            continue;
        }
        // scan until '>' outside quotes
        let mut j = i + 1;
        let mut q = 0u8;
        let mut gt = None;
        while j < bytes.len() {
            if q != 0 {
                if bytes[j] == q {
                    q = 0;
                }
            } else if bytes[j] == b'"' || bytes[j] == b'\'' {
                q = bytes[j];
            } else if bytes[j] == b'>' {
                gt = Some(j);
                break;
            }
            j += 1;
        }
        let gt_pos = gt.ok_or(CalcError::Value)?;
        let inside = src[i + 1..gt_pos].trim();
        i = gt_pos + 1;
        if let Some(close_raw) = inside.strip_prefix('/') {
            let cname_full = close_raw.trim();
            let cname = match cname_full.find(':') {
                Some(c) => &cname_full[c + 1..],
                None => cname_full,
            };
            if stack.len() <= 1 {
                return Err(CalcError::Value);
            }
            let popped = match stack.pop() {
                Some(n) => n,
                None => return Err(CalcError::Value),
            };
            if popped.name != cname {
                return Err(CalcError::Value);
            }
            if let Some(parent) = stack.last_mut() {
                parent.children.push(popped);
            }
            continue;
        }

        let self_close = inside.ends_with('/');
        let core = if self_close {
            inside[..inside.len() - 1].trim_end()
        } else {
            inside
        };
        let sp = core
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(core.len());
        let raw_name = &core[..sp];
        if raw_name.is_empty() {
            return Err(CalcError::Value);
        }
        let local_name = match raw_name.find(':') {
            Some(c) => &raw_name[c + 1..],
            None => raw_name,
        };
        let mut attrs = Vec::new();
        let mut arest = core[sp..].trim();
        while !arest.is_empty() {
            let eq = match arest.find('=') {
                Some(pos) => pos,
                None => break,
            };
            let ak_raw = arest[..eq].trim();
            let ak = match ak_raw.find(':') {
                Some(c) => &ak_raw[c + 1..],
                None => ak_raw,
            };
            let av_rest = arest[eq + 1..].trim_start();
            let qc = match av_rest.as_bytes().first() {
                Some(&b) => b,
                None => break,
            };
            if qc != b'"' && qc != b'\'' {
                break;
            }
            let end_q = match av_rest[1..].find(qc as char) {
                Some(pos) => pos,
                None => return Err(CalcError::Value),
            };
            attrs.push((ak.to_owned(), unescape_basic_xml(&av_rest[1..1 + end_q])));
            arest = av_rest[1 + end_q + 1..].trim_start();
        }
        let node = DomNode {
            name: local_name.to_owned(),
            attrs,
            text_chunks: Vec::new(),
            children: Vec::new(),
        };
        if self_close {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            }
        } else {
            stack.push(node);
        }
    }
    if stack.len() != 1 {
        return Err(CalcError::Value);
    }
    let doc = match stack.pop() {
        Some(d) => d,
        None => return Err(CalcError::Value),
    };
    if doc.children.is_empty() {
        return Err(CalcError::Value);
    }
    Ok(doc)
}

pub(super) fn collect_descendants<'a>(node: &'a DomNode, out: &mut Vec<&'a DomNode>) {
    for c in &node.children {
        out.push(c);
        collect_descendants(c, out);
    }
}

pub fn fn_filterxml(xml: &str, xpath: &str) -> Result<ArrayGrid, CalcError> {
    let xp = xpath.trim();
    if xp.is_empty() || xml.trim().is_empty() {
        return Err(CalcError::Value);
    }
    let doc = parse_dom_xml(xml)?;

    // Tokenize XPath steps preserving '//' recursive descent vs '/' child steps
    let mut steps: Vec<(bool, &str)> = Vec::new();
    let mut rest = xp;
    while !rest.is_empty() {
        let deep = if let Some(r) = rest.strip_prefix("//") {
            rest = r;
            true
        } else if let Some(r) = rest.strip_prefix('/') {
            rest = r;
            false
        } else {
            false
        };
        if rest.is_empty() {
            return Err(CalcError::Value);
        }
        // find next '/' outside brackets/quotes
        let rb = rest.as_bytes();
        let mut k = 0usize;
        let mut brk = 0i32;
        let mut q = 0u8;
        while k < rb.len() {
            if q != 0 {
                if rb[k] == q {
                    q = 0;
                }
            } else if rb[k] == b'"' || rb[k] == b'\'' {
                q = rb[k];
            } else if rb[k] == b'[' {
                brk += 1;
            } else if rb[k] == b']' {
                brk -= 1;
            } else if rb[k] == b'/' && brk == 0 {
                break;
            }
            k += 1;
        }
        steps.push((deep, &rest[..k]));
        rest = &rest[k..];
    }

    let mut current: Vec<&DomNode> = vec![&doc];
    let mut extracted_strings: Option<Vec<String>> = None;

    for (si, &(deep, step_raw)) in steps.iter().enumerate() {
        if let Some(attr_name) = step_raw.strip_prefix('@') {
            if si + 1 != steps.len() {
                return Err(CalcError::Value);
            }
            let target_a = match attr_name.find(':') {
                Some(c) => &attr_name[c + 1..],
                None => attr_name,
            };
            let mut vals = Vec::new();
            for n in &current {
                let mut pool = Vec::new();
                if deep {
                    collect_descendants(n, &mut pool);
                } else {
                    pool.push(*n);
                }
                for cand in pool {
                    for (k, v) in &cand.attrs {
                        if target_a == "*" || k == target_a {
                            vals.push(v.clone());
                        }
                    }
                }
            }
            extracted_strings = Some(vals);
            break;
        }
        if step_raw == "text()" {
            if si + 1 != steps.len() {
                return Err(CalcError::Value);
            }
            let vals: Vec<String> = current.iter().map(|n| n.full_text()).collect();
            extracted_strings = Some(vals);
            break;
        }

        let (tag_part, pred_opt) = match step_raw.find('[') {
            Some(lb) if step_raw.ends_with(']') => (
                &step_raw[..lb],
                Some(step_raw[lb + 1..step_raw.len() - 1].trim()),
            ),
            Some(_) => return Err(CalcError::Value),
            None => (step_raw, None),
        };
        let local_tag = match tag_part.find(':') {
            Some(c) => &tag_part[c + 1..],
            None => tag_part,
        };

        let mut next_nodes: Vec<&DomNode> = Vec::new();
        for n in &current {
            let mut cands = Vec::new();
            if deep {
                collect_descendants(n, &mut cands);
            } else {
                for ch in &n.children {
                    cands.push(ch);
                }
            }
            let mut matched: Vec<&DomNode> = cands
                .into_iter()
                .filter(|c| local_tag == "*" || c.name == local_tag)
                .collect();

            if let Some(pred) = pred_opt {
                if let Ok(idx1) = pred.parse::<usize>() {
                    if idx1 >= 1 && idx1 <= matched.len() {
                        matched = vec![matched[idx1 - 1]];
                    } else {
                        matched.clear();
                    }
                } else if pred == "last()" {
                    if let Some(last) = matched.pop() {
                        matched = vec![last];
                    }
                } else if let Some(rest_a) = pred.strip_prefix('@') {
                    if let Some(eq_p) = rest_a.find('=') {
                        let ak = rest_a[..eq_p].trim();
                        let av = rest_a[eq_p + 1..]
                            .trim()
                            .trim_matches('"')
                            .trim_matches('\'');
                        matched.retain(|c| c.attrs.iter().any(|(k, v)| k == ak && v == av));
                    } else {
                        matched.retain(|c| c.attrs.iter().any(|(k, _)| k == rest_a.trim()));
                    }
                } else if let Some(eq_p) = pred.find('=') {
                    let child_k = pred[..eq_p].trim();
                    let child_v = pred[eq_p + 1..].trim().trim_matches('"').trim_matches('\'');
                    matched.retain(|c| {
                        c.children
                            .iter()
                            .any(|ch| ch.name == child_k && ch.full_text().trim() == child_v)
                    });
                }
            }
            next_nodes.extend(matched);
        }
        current = next_nodes;
    }

    let raw_strings = match extracted_strings {
        Some(v) => v,
        None => current.into_iter().map(|n| n.full_text()).collect(),
    };
    if raw_strings.is_empty() {
        return Err(CalcError::Value);
    }
    if raw_strings.len() > MAX_ARRAY_CELL_BUDGET {
        return Err(CalcError::Num);
    }
    let cells: Vec<CellValue> = raw_strings
        .into_iter()
        .map(|s| {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                if let Ok(n) = trimmed.parse::<f64>() {
                    if n.is_finite() {
                        return CellValue::Number(n);
                    }
                }
            }
            CellValue::Text(s)
        })
        .collect();
    let rows = u32::try_from(cells.len()).map_err(|_| CalcError::Value)?;
    ArrayGrid::new(rows, 1, cells)
}

pub fn fn_cell_info(
    info_type: &str,
    target_opt: Option<(SheetId, &SparseSheet, CellRect)>,
    current_sheet: SheetId,
    caller: CellAddr,
    wb: &dyn WorkbookView,
) -> Result<CellValue, CalcError> {
    let key = info_type.trim().to_ascii_lowercase();
    let (sid, sh, addr) = match target_opt {
        Some((s, sheet, r)) => (
            s,
            sheet,
            CellAddr {
                row: r.min_row,
                col: r.min_col,
            },
        ),
        None => {
            let sheet = wb.sheet(current_sheet).ok_or(CalcError::Ref)?;
            (current_sheet, sheet, caller)
        }
    };
    let anchor_str = format!("${}${}", xlsx6_grid::col_to_letters(addr.col), addr.row);
    match key.as_str() {
        "address" => {
            if sid == current_sheet {
                Ok(CellValue::Text(anchor_str))
            } else {
                let sh_name = if sh.name.contains(' ') {
                    format!("'{}'", sh.name.replace('\'', "''"))
                } else {
                    sh.name.clone()
                };
                Ok(CellValue::Text(format!("{}!{}", sh_name, anchor_str)))
            }
        }
        "col" => Ok(CellValue::Number(addr.col as f64)),
        "row" => Ok(CellValue::Number(addr.row as f64)),
        "contents" => Ok(match sh.get_value(addr) {
            CellValue::Blank => CellValue::Number(0.0),
            other => other,
        }),
        "type" => {
            let code = match sh.get_value(addr) {
                CellValue::Blank => "b",
                CellValue::Text(_) => "l",
                _ => "v",
            };
            Ok(CellValue::Text(code.to_owned()))
        }
        "width" => {
            let w = sh
                .col_widths
                .iter()
                .find(|cw| addr.col >= cw.min_col && addr.col <= cw.max_col)
                .map(|cw| (cw.width - 0.71).max(0.0).round())
                .unwrap_or_else(|| {
                    sh.default_col_width
                        .map(|dw| (dw - 0.71).max(0.0).round())
                        .unwrap_or(sh.base_col_width as f64)
                });
            Ok(CellValue::Number(w))
        }
        "filename" => Ok(CellValue::Text(String::new())),
        "format" => Ok(CellValue::Text("G".to_owned())),
        "protect" => Ok(CellValue::Number(1.0)),
        "prefix" => Ok(CellValue::Text(String::new())),
        "color" | "parentheses" => Ok(CellValue::Number(0.0)),
        _ => Err(CalcError::Value),
    }
}

pub fn fn_info_env(type_text: &str, wb: &dyn WorkbookView) -> Result<CellValue, CalcError> {
    match type_text.trim().to_ascii_lowercase().as_str() {
        "numfile" => Ok(CellValue::Number(wb.sheet_count() as f64)),
        "origin" => Ok(CellValue::Text("$A:$A$1".to_owned())),
        "osversion" => Ok(CellValue::Text("xlsx6 Pure-Rust 1.0".to_owned())),
        "recalc" => Ok(CellValue::Text("Automatic".to_owned())),
        "release" => Ok(CellValue::Text("16.0".to_owned())),
        "system" => Ok(CellValue::Text("pcdos".to_owned())),
        "directory" => Ok(CellValue::Text("/".to_owned())),
        _ => Err(CalcError::Value),
    }
}

pub fn fn_getpivotdata(
    data_field: &str,
    sheet: &SparseSheet,
    top_left: CellAddr,
    pairs: &[(String, String)],
) -> Result<CellValue, CalcError> {
    if data_field.trim().is_empty() {
        return Err(CalcError::Ref);
    }
    let ext = sheet.extent().ok_or(CalcError::Ref)?;
    if top_left.row > ext.max_row || top_left.col > ext.max_col {
        return Err(CalcError::Ref);
    }
    // Scan contiguous pivot block starting from top_left
    let max_r = ext.max_row.min(top_left.row.saturating_add(5000));
    let max_c = ext.max_col.min(top_left.col.saturating_add(256));
    let cell_txt = |r: u32, c: u16| -> String {
        match sheet.get_value(CellAddr { row: r, col: c }) {
            CellValue::Text(s) => s,
            CellValue::Number(n) => format!("{}", n),
            CellValue::Bool(b) => {
                if b {
                    "TRUE".to_owned()
                } else {
                    "FALSE".to_owned()
                }
            }
            _ => String::new(),
        }
    };

    // Locate header row (top_left.row or top_left.row + 1 when column header banner precedes it)
    let mut header_row = top_left.row;
    let mut target_col_opt: Option<u16> = None;
    let df_low = data_field.trim().to_lowercase();
    for hr in top_left.row..=(top_left.row + 2).min(max_r) {
        for c in top_left.col..=max_c {
            let h = cell_txt(hr, c).trim().to_lowercase();
            if !h.is_empty()
                && (h == df_low
                    || h == format!("sum of {}", df_low)
                    || h == format!("count of {}", df_low)
                    || h == format!("average of {}", df_low)
                    || h.ends_with(&format!(" of {}", df_low)))
            {
                header_row = hr;
                target_col_opt = Some(c);
                break;
            }
        }
        if target_col_opt.is_some() {
            break;
        }
    }

    // If pairs specify a column dimension item (e.g. col headers above or on header_row), refine target_col
    let mut row_filters: Vec<(Option<u16>, String)> = Vec::new();
    for (field, item) in pairs {
        let f_low = field.trim().to_lowercase();
        let it_low = item.trim().to_lowercase();
        let mut matched_field_col = None;
        for c in top_left.col..=max_c {
            if cell_txt(header_row, c).trim().to_lowercase() == f_low {
                matched_field_col = Some(c);
                break;
            }
        }
        if matched_field_col.is_some() {
            row_filters.push((matched_field_col, it_low));
        } else {
            // Check if item matches a column header directly across header_row
            let mut found_col_item = None;
            for c in top_left.col..=max_c {
                if cell_txt(header_row, c).trim().to_lowercase() == it_low {
                    found_col_item = Some(c);
                    break;
                }
            }
            if let Some(ci) = found_col_item {
                target_col_opt = Some(ci);
            } else {
                row_filters.push((None, it_low));
            }
        }
    }

    let val_col = target_col_opt.unwrap_or(max_c);
    if pairs.is_empty() || row_filters.is_empty() {
        // Return Grand Total row (bottom-most populated row of pivot block) if present
        for r in ((header_row + 1)..=max_r).rev() {
            let lbl = cell_txt(r, top_left.col).trim().to_lowercase();
            if lbl.contains("grand total") || lbl == "total" {
                let v = sheet.get_value(CellAddr {
                    row: r,
                    col: val_col,
                });
                if !v.is_blank() {
                    return Ok(v);
                }
            }
        }
    }

    for r in (header_row + 1)..=max_r {
        let ok = row_filters.iter().all(|(col_opt, want)| match col_opt {
            Some(fc) => cell_txt(r, *fc).trim().to_lowercase() == *want,
            None => {
                (top_left.col..val_col).any(|cc| cell_txt(r, cc).trim().to_lowercase() == *want)
            }
        });
        if ok && !row_filters.is_empty() {
            let v = sheet.get_value(CellAddr {
                row: r,
                col: val_col,
            });
            if !v.is_blank() {
                return Ok(v);
            }
        }
    }
    Err(CalcError::Ref)
}
