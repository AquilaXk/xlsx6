use std::collections::{HashMap, HashSet};

use xlsx6_formula::{parse_formula, DepGraph, FormulaEvalMode, QueryStats};
use xlsx6_grid::{
    CalcMode, CellAddr, CellRect, CellValue, DefinedNameRecord, GridLocaleId, SheetId, SheetKind,
    SparseSheet, StoredCell, TableSpec,
};
use xlsx6_ooxml::{
    compare_xlsx_bytes, decode_xlsx_with_limits, decrypt_agile_ooxml_bytes,
    encode_xlsx_with_schema_and_kind, encrypt_agile_ooxml_bytes, AgileCryptoLimits,
    AgileEncryptionProfile, AgileEntropy, CryptoError, DiffOptions, OoxmlError, OoxmlFormulaKind,
    OoxmlSecurityLimits, WorkbookDiffReport,
};

use crate::editor_meta::EditorMetadata;
use crate::{CellNote, WorkbookEngine};

impl WorkbookEngine {
    /// Serializes this workbook to `.xlsx` bytes and diffs it against `other_xlsx` using `opts`.
    pub fn diff_against_xlsx_bytes(
        &self,
        other_xlsx: &[u8],
        opts: &DiffOptions,
    ) -> Result<WorkbookDiffReport, OoxmlError> {
        let my_bytes = self.to_xlsx_bytes();
        compare_xlsx_bytes(&my_bytes, other_xlsx, opts)
    }

    /// Serializes the entire workbook (sheets, styles, formulas, tables, metadata) into OOXML `.xlsx` bytes.
    pub fn to_xlsx_bytes(&self) -> Vec<u8> {
        let records: Vec<DefinedNameRecord> = if !self.defined_name_records.is_empty() {
            self.defined_name_records.clone()
        } else {
            self.scoped_defined_names
                .iter()
                .map(|(n, sid, f)| DefinedNameRecord {
                    name: n.clone(),
                    local_sheet_id: *sid,
                    formula: f.clone(),
                    hidden: n == "_xlnm._FilterDatabase",
                    comment: None,
                })
                .collect()
        };
        let mut sheet_f_modes: Vec<Vec<(CellAddr, OoxmlFormulaKind)>> =
            vec![Vec::new(); self.sheets.len()];
        for (&packed, &mode) in &self.formula_modes {
            let s_idx = packed.sheet().0 as usize;
            if s_idx < sheet_f_modes.len() {
                let kind = match mode {
                    FormulaEvalMode::LegacyScalar => OoxmlFormulaKind::LegacyScalar,
                    FormulaEvalMode::DynamicArray => OoxmlFormulaKind::DynamicArray,
                    FormulaEvalMode::FixedCseArray(r) => OoxmlFormulaKind::FixedCseArray(r),
                    _ => OoxmlFormulaKind::DynamicArray,
                };
                sheet_f_modes[s_idx].push((packed.addr(), kind));
            }
        }
        let has_dyn = !self.dynamic_anchors.is_empty()
            || sheet_f_modes.iter().any(|v| {
                v.iter()
                    .any(|(_, k)| matches!(k, OoxmlFormulaKind::DynamicArray))
            });
        let mut effective_preserved = self.preserved_parts.clone();
        let needs_sidecar = self
            .preserved_parts
            .contains_key(crate::json_bridge::XLSX6_METADATA_PART_PATH)
            || has_extended_non_ooxml_metadata(&self.editor_meta);
        if needs_sidecar {
            if let Some(meta_json) =
                crate::json_bridge::encode_editor_metadata_json(&self.editor_meta, &self.styles)
            {
                effective_preserved.insert(
                    crate::json_bridge::XLSX6_METADATA_PART_PATH.to_owned(),
                    meta_json.into_bytes(),
                );
            } else {
                effective_preserved.remove(crate::json_bridge::XLSX6_METADATA_PART_PATH);
            }
        } else {
            effective_preserved.remove(crate::json_bridge::XLSX6_METADATA_PART_PATH);
        }

        // Emit standard ECMA-376 xl/comments{N}.xml when cell_notes exist and differ from
        // any preserved original comments part (avoiding unnecessary mutation on lossless roundtrip).
        for s_idx in 0..self.sheets.len() {
            let sid = SheetId(s_idx as u16);
            let sheet_notes: Vec<(CellAddr, &CellNote)> = self
                .editor_meta
                .cell_notes
                .iter()
                .filter_map(|(&(s, addr), note)| if s == sid { Some((addr, note)) } else { None })
                .collect();
            let c_part = format!("xl/comments{}.xml", s_idx + 1);
            if !sheet_notes.is_empty() {
                let unchanged_original = self
                    .preserved_parts
                    .get(&c_part)
                    .and_then(|raw| std::str::from_utf8(raw).ok())
                    .map(|xml| {
                        let parsed = crate::ooxml_extended_io::parse_legacy_comments_xml(xml);
                        if parsed.len() != sheet_notes.len() {
                            return false;
                        }
                        let existing: std::collections::BTreeMap<CellAddr, (String, String)> =
                            parsed
                                .into_iter()
                                .map(|(a, n)| (a, (n.author, n.text)))
                                .collect();
                        sheet_notes.iter().all(|(a, n)| {
                            existing
                                .get(a)
                                .map(|(ea, et)| ea == &n.author && et == &n.text)
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
                if !unchanged_original {
                    let c_xml =
                        crate::ooxml_extended_io::serialize_legacy_comments_xml(&sheet_notes);
                    effective_preserved.insert(c_part, c_xml.into_bytes());
                }
            }
        }

        let base_zip = encode_xlsx_with_schema_and_kind(
            &self.sheets,
            &self.styles,
            self.date_1904,
            &self.calc_pr,
            &self.workbook_view,
            &records,
            &self.tables,
            &sheet_f_modes,
            has_dyn,
            Some(self.workbook_content_kind),
            &effective_preserved,
        );

        let need_xml_inject = self.editor_meta.workbook_protection.lock_structure
            || self.editor_meta.workbook_protection.lock_windows
            || self
                .editor_meta
                .workbook_protection
                .legacy_password_hash
                .is_some()
            || !self.editor_meta.sheet_protections.is_empty()
            || !self.editor_meta.data_validations.is_empty();
        if !need_xml_inject {
            return base_zip;
        }
        inject_ooxml_editor_metadata_tags(&base_zip, &self.editor_meta, &self.sheets)
            .unwrap_or(base_zip)
    }

    /// Decodes an OOXML `.xlsx` archive into a `WorkbookEngine`, preserving cached formula values without recalculating.
    pub fn from_xlsx_bytes_cached(bytes: &[u8]) -> Result<Self, OoxmlError> {
        Self::from_xlsx_bytes_cached_with_limits(bytes, &OoxmlSecurityLimits::default())
    }

    /// Decodes an OOXML `.xlsx` archive using caller-supplied Fail-Closed [`OoxmlSecurityLimits`],
    /// preserving cached formula values without recalculating.
    pub fn from_xlsx_bytes_cached_with_limits(
        bytes: &[u8],
        limits: &OoxmlSecurityLimits,
    ) -> Result<Self, OoxmlError> {
        let pkg = decode_xlsx_with_limits(bytes, limits)?;
        let sheets = if pkg.sheets.is_empty() {
            vec![SparseSheet::new("Sheet1")]
        } else {
            pkg.sheets
        };
        let mut defined_ranges = HashMap::new();
        let mut defined_formulas = HashMap::new();
        for (name, local_sid, target) in &pkg.scoped_defined_names {
            let scope = local_sid.map(SheetId);
            let upper = name.to_ascii_uppercase();
            let mut matched_range = false;
            if let Some(bang) = target.find('!') {
                let sh_part = target[..bang].trim().trim_matches('\'').replace("''", "'");
                let rg_part = target[bang + 1..].trim();
                if !rg_part.contains('(') && !rg_part.contains(',') {
                    if let Some(pos) = sheets
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&sh_part))
                    {
                        if let Ok(rect) = CellRect::from_a1_range(rg_part) {
                            defined_ranges
                                .insert((scope, upper.clone()), (SheetId(pos as u16), rect));
                            matched_range = true;
                        }
                    }
                }
            }
            if !matched_range {
                let f_str = if target.starts_with('=') {
                    target.clone()
                } else {
                    format!("={}", target)
                };
                defined_formulas.insert((scope, upper), f_str);
            }
        }
        let mut formula_modes = HashMap::new();
        for (s_idx, modes) in pkg.sheet_formula_modes.into_iter().enumerate() {
            let sid = SheetId(s_idx as u16);
            for (addr, kind) in modes {
                let fm = match kind {
                    OoxmlFormulaKind::LegacyScalar => FormulaEvalMode::LegacyScalar,
                    OoxmlFormulaKind::DynamicArray => FormulaEvalMode::DynamicArray,
                    OoxmlFormulaKind::FixedCseArray(r) => FormulaEvalMode::FixedCseArray(r),
                    _ => FormulaEvalMode::DynamicArray,
                };
                formula_modes.insert(addr.pack(sid).without_anchors(), fm);
            }
        }
        let mut engine = Self {
            sheets,
            styles: pkg.styles,
            date_1904: pkg.date_1904,
            date_system: pkg.date_system,
            workbook_content_kind: pkg.workbook_content_kind,
            locale: GridLocaleId::EnUs,
            pinned_now_serial: pkg.pinned_now_serial,
            calc_pr: pkg.calc_pr,
            workbook_view: pkg.workbook_view,
            defined_name_records: pkg.defined_name_records,
            defined_ranges,
            defined_formulas,
            scoped_defined_names: pkg.scoped_defined_names,
            tables: pkg.tables,
            dag: DepGraph::new(),
            asts: HashMap::new(),
            formula_modes,
            spill_rects: HashMap::new(),
            dynamic_anchors: HashSet::new(),
            preserved_parts: pkg.preserved_parts,
            editor_meta: EditorMetadata::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_stats: QueryStats::default(),
        };
        restore_editor_metadata_from_xlsx(&mut engine, bytes, limits);
        Ok(engine)
    }

    /// Decodes an OOXML `.xlsx` archive into a `WorkbookEngine` and recalculates all formulas.
    pub fn from_xlsx_bytes(bytes: &[u8]) -> Result<Self, OoxmlError> {
        Self::from_xlsx_bytes_with_limits(bytes, &OoxmlSecurityLimits::default())
    }

    /// Decodes an OOXML `.xlsx` archive using caller-supplied Fail-Closed [`OoxmlSecurityLimits`]
    /// and recalculates all formulas.
    pub fn from_xlsx_bytes_with_limits(
        bytes: &[u8],
        limits: &OoxmlSecurityLimits,
    ) -> Result<Self, OoxmlError> {
        let pkg = decode_xlsx_with_limits(bytes, limits)?;
        let sheets = if pkg.sheets.is_empty() {
            vec![SparseSheet::new("Sheet1")]
        } else {
            pkg.sheets
        };

        let mut defined_ranges = HashMap::new();
        let mut defined_formulas = HashMap::new();
        for (name, local_sid, target) in &pkg.scoped_defined_names {
            let scope = local_sid.map(SheetId);
            let upper = name.to_ascii_uppercase();
            let mut matched_range = false;
            if let Some(bang) = target.find('!') {
                let sh_part = target[..bang].trim().trim_matches('\'').replace("''", "'");
                let rg_part = target[bang + 1..].trim();
                if !rg_part.contains('(') && !rg_part.contains(',') {
                    if let Some(pos) = sheets
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&sh_part))
                    {
                        if let Ok(rect) = CellRect::from_a1_range(rg_part) {
                            defined_ranges
                                .insert((scope, upper.clone()), (SheetId(pos as u16), rect));
                            matched_range = true;
                        }
                    }
                }
            }
            if !matched_range {
                let f_str = if target.starts_with('=') {
                    target.clone()
                } else {
                    format!("={}", target)
                };
                defined_formulas.insert((scope, upper), f_str);
            }
        }

        let mut formula_modes = HashMap::new();
        for (s_idx, modes) in pkg.sheet_formula_modes.into_iter().enumerate() {
            let sid = SheetId(s_idx as u16);
            for (addr, kind) in modes {
                let fm = match kind {
                    OoxmlFormulaKind::LegacyScalar => FormulaEvalMode::LegacyScalar,
                    OoxmlFormulaKind::DynamicArray => FormulaEvalMode::DynamicArray,
                    OoxmlFormulaKind::FixedCseArray(r) => FormulaEvalMode::FixedCseArray(r),
                    _ => FormulaEvalMode::DynamicArray,
                };
                formula_modes.insert(addr.pack(sid).without_anchors(), fm);
            }
        }

        let mut engine = Self {
            sheets,
            styles: pkg.styles,
            date_1904: pkg.date_1904,
            date_system: pkg.date_system,
            workbook_content_kind: pkg.workbook_content_kind,
            locale: GridLocaleId::EnUs,
            pinned_now_serial: pkg.pinned_now_serial,
            defined_ranges,
            defined_formulas,
            calc_pr: pkg.calc_pr,
            workbook_view: pkg.workbook_view,
            defined_name_records: pkg.defined_name_records,
            scoped_defined_names: pkg.scoped_defined_names,
            tables: pkg.tables,
            dag: DepGraph::new(),
            asts: HashMap::new(),
            formula_modes,
            spill_rects: HashMap::new(),
            dynamic_anchors: HashSet::new(),
            preserved_parts: pkg.preserved_parts,
            editor_meta: EditorMetadata::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_stats: QueryStats::default(),
        };

        let sheet_names: Vec<String> = engine.sheets.iter().map(|s| s.name.clone()).collect();
        let defs = engine.defined_ranges.clone();
        let resolve_s = |name: &str| -> Option<SheetId> {
            sheet_names
                .iter()
                .position(|sn| sn.eq_ignore_ascii_case(name))
                .map(|i| SheetId(i as u16))
        };

        let mut formula_roots = Vec::new();
        for idx in 0..engine.sheets.len() {
            let sid = SheetId(idx as u16);
            let resolve_n = |name: &str| -> Option<(SheetId, CellRect)> {
                let up = name.to_ascii_uppercase();
                defs.get(&(Some(sid), up.clone()))
                    .or_else(|| defs.get(&(None, up)))
                    .copied()
            };
            let formulas: Vec<(CellAddr, String)> = engine.sheets[idx]
                .iter_all_rows()
                .into_iter()
                .flat_map(|(r, cells)| {
                    cells.into_iter().filter_map(move |(c, cell)| {
                        cell.raw_formula
                            .as_ref()
                            .map(|f| (CellAddr { row: r, col: c }, f.clone()))
                    })
                })
                .collect();

            for (addr, raw_f) in formulas {
                let packed = addr.pack(sid);
                match parse_formula(&raw_f) {
                    Ok(ast) => {
                        let tbls = engine.tables.clone();
                        let resolve_t =
                            |sh: SheetId, ca: CellAddr, tn: Option<&str>| -> Option<TableSpec> {
                                match tn {
                                    Some(n) => tbls
                                        .iter()
                                        .find(|t| {
                                            t.name.eq_ignore_ascii_case(n)
                                                || t.display_name.eq_ignore_ascii_case(n)
                                        })
                                        .cloned(),
                                    None => tbls
                                        .iter()
                                        .find(|t| t.sheet_id == sh && t.rect.contains(ca))
                                        .cloned(),
                                }
                            };
                        engine.dag.bind_expr_with_tables(
                            packed, &ast, &resolve_s, &resolve_n, &resolve_t,
                        );
                        engine.asts.insert(packed, ast);
                        formula_roots.push(packed);
                    }
                    Err(e) => {
                        if let Some(existing) = engine.sheets[idx].get(addr).cloned() {
                            engine.sheets[idx].set_cell(
                                addr,
                                StoredCell {
                                    value: CellValue::Error(e),
                                    ..existing
                                },
                            );
                        }
                    }
                }
            }
        }
        restore_editor_metadata_from_xlsx(&mut engine, bytes, limits);
        if !formula_roots.is_empty() {
            let skip_manual_load_recalc = engine.calc_pr.calc_mode == CalcMode::Manual
                && !engine.calc_pr.full_calc_on_load
                && !engine.calc_pr.force_full_calc
                && formula_roots.iter().all(|pk| {
                    !engine.sheets[pk.sheet().0 as usize]
                        .get_value(pk.addr())
                        .is_blank()
                });
            if !skip_manual_load_recalc {
                engine.recalc_from_internal(&formula_roots, true);
            }
        }
        Ok(engine)
    }

    /// Decrypts an Agile-encrypted OLE2 OOXML workbook using `password` and `crypto_limits`,
    /// then opens the decrypted `.xlsx` bytes under `ooxml_limits`.
    pub fn from_encrypted_xlsx_bytes(
        bytes: &[u8],
        password: &str,
        crypto_limits: AgileCryptoLimits,
        ooxml_limits: &OoxmlSecurityLimits,
    ) -> Result<Self, crate::EngineError> {
        let plain = decrypt_agile_ooxml_bytes(bytes, password, crypto_limits)?;
        Ok(Self::from_xlsx_bytes_with_limits(&plain, ooxml_limits)?)
    }

    /// Serializes this workbook to standard OOXML `.xlsx` bytes and wraps it in an
    /// Agile-encrypted OLE2 CFB container using `password`, `profile`, and caller-supplied `entropy`.
    pub fn to_encrypted_xlsx_bytes(
        &self,
        password: &str,
        profile: AgileEncryptionProfile,
        entropy: &AgileEntropy,
    ) -> Result<Vec<u8>, CryptoError> {
        let plain = self.to_xlsx_bytes();
        encrypt_agile_ooxml_bytes(&plain, password, profile, entropy)
    }
}

fn inject_ooxml_editor_metadata_tags(
    zip_bytes: &[u8],
    meta: &EditorMetadata,
    sheets: &[SparseSheet],
) -> Option<Vec<u8>> {
    let mut parts = xlsx6_ooxml::read_opc_zip(zip_bytes).ok()?;
    let wb_prot_xml =
        crate::ooxml_extended_io::serialize_workbook_protection_xml(&meta.workbook_protection);
    if !wb_prot_xml.is_empty() {
        if let Some(wb_bytes) = parts.get_mut("xl/workbook.xml") {
            if let Ok(wb_str) = std::str::from_utf8(wb_bytes) {
                if !wb_str.contains("<workbookProtection") {
                    if let Some(pos) = wb_str.find("<sheets") {
                        let mut patched = String::with_capacity(wb_str.len() + wb_prot_xml.len());
                        patched.push_str(&wb_str[..pos]);
                        patched.push_str(&wb_prot_xml);
                        patched.push_str(&wb_str[pos..]);
                        *wb_bytes = patched.into_bytes();
                    }
                }
            }
        }
    }

    let mut ws_num = 0usize;
    for (s_idx, sheet) in sheets.iter().enumerate() {
        if sheet.kind != SheetKind::Worksheet {
            continue;
        }
        ws_num += 1;
        let sid = SheetId(s_idx as u16);
        let sp_xml = meta
            .sheet_protections
            .get(&sid)
            .map(crate::ooxml_extended_io::serialize_sheet_protection_xml)
            .unwrap_or_default();
        let dv_xml = meta
            .data_validations
            .get(&sid)
            .map(|r| crate::ooxml_extended_io::serialize_data_validations_xml(r))
            .unwrap_or_default();
        if sp_xml.is_empty() && dv_xml.is_empty() {
            continue;
        }
        let sh_path = format!("xl/worksheets/sheet{}.xml", ws_num);
        if let Some(sh_bytes) = parts.get_mut(&sh_path) {
            if let Ok(sh_str) = std::str::from_utf8(sh_bytes) {
                let mut patched = sh_str.to_owned();
                if !sp_xml.is_empty() && !patched.contains("<sheetProtection") {
                    if let Some(end_sd) = patched.find("</sheetData>") {
                        let ins = end_sd + "</sheetData>".len();
                        patched.insert_str(ins, &sp_xml);
                    }
                }
                if !dv_xml.is_empty() && !patched.contains("<dataValidations") {
                    let ins = patched
                        .find("<pageMargins")
                        .or_else(|| patched.find("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &dv_xml);
                }
                *sh_bytes = patched.into_bytes();
            }
        }
    }
    Some(xlsx6_ooxml::write_opc_zip(&parts))
}

fn has_extended_non_ooxml_metadata(meta: &EditorMetadata) -> bool {
    !meta.custom_named_styles.is_empty()
        || !meta.sheet_outlines.is_empty()
        || !meta.print_layouts.is_empty()
        || !meta.row_default_styles.is_empty()
        || !meta.col_default_styles.is_empty()
        || !meta.cell_protection_flags.is_empty()
        || !meta.scenarios.is_empty()
        || !meta.pivot_tables.is_empty()
        || !meta.pivot_slicers.is_empty()
        || !meta.sparkline_groups.is_empty()
        || !meta.charts.is_empty()
        || meta.cell_notes.values().any(|n| {
            !n.replies.is_empty()
                || n.resolved
                || (n.created_utc_serial != 0.0 && (n.created_utc_serial - 46159.0).abs() > 1e-9)
        })
}

fn restore_editor_metadata_from_xlsx(
    engine: &mut WorkbookEngine,
    raw_xlsx: &[u8],
    limits: &OoxmlSecurityLimits,
) {
    if let Some(json_bytes) = engine
        .preserved_parts
        .get(crate::json_bridge::XLSX6_METADATA_PART_PATH)
        .cloned()
    {
        if let Ok(json_str) = std::str::from_utf8(&json_bytes) {
            if let Ok(restored) =
                crate::json_bridge::decode_editor_metadata_json(json_str, &mut engine.styles)
            {
                engine.editor_meta = restored;
                return;
            }
        }
    }

    // Fallback: parse standard ECMA-376 OOXML tags from third-party workbooks!
    let parts = match xlsx6_ooxml::read_opc_zip_with_limits(raw_xlsx, &limits.zip) {
        Ok(p) => p,
        Err(_) => return,
    };
    if let Some(wb_bytes) = parts.get("xl/workbook.xml") {
        if let Ok(wb_xml) = std::str::from_utf8(wb_bytes) {
            if let Some(wp) = crate::ooxml_extended_io::parse_workbook_protection_xml(wb_xml) {
                engine.editor_meta.workbook_protection = wp;
            }
        }
    }
    for s_idx in 0..engine.sheets.len() {
        let sid = SheetId(s_idx as u16);
        let sh_path = engine.sheets[s_idx]
            .ooxml_part_path
            .clone()
            .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", s_idx + 1));
        if engine.sheets[s_idx].kind == SheetKind::Worksheet {
            if let Some(sh_bytes) = parts.get(&sh_path) {
                if let Ok(sh_xml) = std::str::from_utf8(sh_bytes) {
                    let dvs = crate::ooxml_extended_io::parse_data_validations_xml(sh_xml);
                    if !dvs.is_empty() {
                        engine.editor_meta.data_validations.insert(sid, dvs);
                    }
                    if let Some(sp) = crate::ooxml_extended_io::parse_sheet_protection_xml(sh_xml) {
                        engine.editor_meta.sheet_protections.insert(sid, sp);
                    }
                }
            }
        }
        let c_path = format!("xl/comments{}.xml", s_idx + 1);
        if let Some(c_bytes) = parts.get(&c_path) {
            if let Ok(c_xml) = std::str::from_utf8(c_bytes) {
                for (addr, note) in crate::ooxml_extended_io::parse_legacy_comments_xml(c_xml) {
                    engine.editor_meta.cell_notes.insert((sid, addr), note);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmodified_comments_preserve_exact_bytes_without_sidecar_and_edits_regenerate() {
        let mut wb = WorkbookEngine::new("Notes");
        wb.set("Notes", "A1", "Check").expect("set A1");
        let orig_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><comments xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><authors><author>Alice</author></authors><commentList><comment ref=\"A1\" authorId=\"0\"><text><r><t>Original Note</t></r></text></comment></commentList></comments>".to_vec();
        wb.preserved_parts
            .insert("xl/comments1.xml".to_owned(), orig_xml.clone());
        let saved_orig = wb.to_xlsx_bytes();

        let reloaded = WorkbookEngine::from_xlsx_bytes_cached(&saved_orig).expect("reload");
        assert!(
            !reloaded
                .preserved_parts()
                .contains_key(crate::json_bridge::XLSX6_METADATA_PART_PATH),
            "standard OOXML comments must not trigger proprietary sidecar"
        );
        let roundtripped = reloaded.to_xlsx_bytes();
        let parts = xlsx6_ooxml::read_opc_zip(&roundtripped).expect("zip");
        assert_eq!(parts.get("xl/comments1.xml"), Some(&orig_xml));
        assert!(!parts.contains_key(crate::json_bridge::XLSX6_METADATA_PART_PATH));

        // Mutating the note must regenerate xl/comments1.xml
        let mut edited = WorkbookEngine::from_xlsx_bytes_cached(&roundtripped).expect("reload2");
        edited
            .set_cell_note("Notes", "A1", CellNote::plain("Bob", "Updated Note"))
            .expect("edit note");
        let after_edit = edited.to_xlsx_bytes();
        let edited_parts = xlsx6_ooxml::read_opc_zip(&after_edit).expect("zip2");
        let new_xml = std::str::from_utf8(edited_parts.get("xl/comments1.xml").expect("comments"))
            .expect("utf8");
        assert!(new_xml.contains("Updated Note") && new_xml.contains("Bob"));
    }

    #[test]
    fn encrypted_xlsx_bytes_and_strict_limits_roundtrip() {
        let mut wb = WorkbookEngine::new("Vault");
        wb.set("Vault", "A1", 10.0).expect("set A1");
        wb.set("Vault", "A2", "=A1*3").expect("set A2");
        wb.recalculate_all();

        let profile = AgileEncryptionProfile {
            key_bits: 128,
            hash_algorithm: xlsx6_ooxml::HashAlgorithm::Sha256,
            spin_count: 32,
        };
        let entropy = AgileEntropy::from_seed(&[0x19u8; 32], profile);
        let encrypted = wb
            .to_encrypted_xlsx_bytes("vault-pass", profile, &entropy)
            .expect("encrypt workbook");

        let opened = WorkbookEngine::from_encrypted_xlsx_bytes(
            &encrypted,
            "vault-pass",
            AgileCryptoLimits::strict(),
            &OoxmlSecurityLimits::strict(),
        )
        .expect("decrypt and open workbook");
        assert_eq!(
            opened.get("Vault", "A2").expect("A2"),
            CellValue::Number(30.0)
        );

        // Tight ZIP limit rejects when max_entries is too small
        let tiny_limits = OoxmlSecurityLimits::new()
            .with_zip_limits(xlsx6_ooxml::ZipSecurityLimits::new().with_max_entries(1));
        let plain = wb.to_xlsx_bytes();
        assert!(matches!(
            WorkbookEngine::from_xlsx_bytes_with_limits(&plain, &tiny_limits),
            Err(OoxmlError::ZipLimitExceeded(_))
        ));
    }
}
