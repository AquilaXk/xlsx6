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
use crate::ooxml_standard_parts::{
    apply_outline_to_worksheet_xml, emit_standard_charts_pivots_slicers, inject_ext_entry,
    parse_ignored_errors_xml, parse_outline_from_worksheet_xml, parse_print_layout_from_sheet,
    parse_scenarios_xml, parse_slicers_xml, parse_sparkline_groups_ooxml, parse_standard_charts,
    parse_standard_pivot_tables, parse_watch_window_ext_xml, serialize_col_breaks_xml,
    serialize_ignored_errors_xml, serialize_row_breaks_xml, serialize_scenarios_xml,
    serialize_sparkline_ext_xml, serialize_watch_window_ext_xml, DataTableFormulaSpec,
    IgnoredErrorEntry, WatchWindowEntry,
};
use crate::{CellNote, EngineError, IntoSheetSelector, WorkbookEngine};

impl WorkbookEngine {
    /// Returns all ignored-error entries registered on `sheet`.
    pub fn ignored_errors(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[IgnoredErrorEntry], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self
            .editor_meta
            .ignored_errors
            .get(&sid)
            .map(Vec::as_slice)
            .unwrap_or(&[]))
    }

    /// Appends a standard OOXML `<ignoredError>` rule to `sheet`.
    pub fn add_ignored_error(
        &mut self,
        sheet: impl IntoSheetSelector,
        entry: IgnoredErrorEntry,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.editor_meta
            .ignored_errors
            .entry(sid)
            .or_default()
            .push(entry);
        Ok(())
    }

    /// Clears all `<ignoredError>` rules on `sheet`.
    pub fn clear_ignored_errors(
        &mut self,
        sheet: impl IntoSheetSelector,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.editor_meta.ignored_errors.remove(&sid);
        Ok(())
    }

    /// Returns all workbook-level Watch Window entries.
    pub fn watch_entries(&self) -> &[WatchWindowEntry] {
        &self.editor_meta.watch_entries
    }

    /// Adds a cell to the workbook Watch Window (deduplicated by sheet name and cell coordinate).
    pub fn add_watch_entry(&mut self, entry: WatchWindowEntry) {
        if !self.editor_meta.watch_entries.contains(&entry) {
            self.editor_meta.watch_entries.push(entry);
        }
    }

    /// Removes matching entries from the workbook Watch Window.
    pub fn remove_watch_entry(&mut self, sheet_name: &str, addr: CellAddr) -> bool {
        let before = self.editor_meta.watch_entries.len();
        self.editor_meta
            .watch_entries
            .retain(|w| !(w.sheet_name == sheet_name && w.addr == addr));
        self.editor_meta.watch_entries.len() != before
    }

    /// Registers a standard OOXML `<f t="dataTable" .../>` descriptor anchored at `(sheet, anchor)`.
    pub fn register_data_table_formula(
        &mut self,
        sheet: impl IntoSheetSelector,
        anchor: CellAddr,
        spec: DataTableFormulaSpec,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.editor_meta.data_tables.insert((sid, anchor), spec);
        Ok(())
    }

    /// Returns all registered What-If data table descriptors across the workbook.
    pub fn data_table_formulas(
        &self,
    ) -> &std::collections::BTreeMap<(SheetId, CellAddr), DataTableFormulaSpec> {
        &self.editor_meta.data_tables
    }

    /// Serializes this workbook to `.xlsx` bytes and diffs it against `other_xlsx` using `opts`.
    pub fn diff_against_xlsx_bytes(
        &self,
        other_xlsx: &[u8],
        opts: &DiffOptions,
    ) -> Result<WorkbookDiffReport, OoxmlError> {
        let my_bytes = self.to_xlsx_bytes();
        compare_xlsx_bytes(&my_bytes, other_xlsx, opts)
    }

    /// Serializes the entire workbook into standard ECMA-376 OOXML `.xlsx` bytes without injecting
    /// any private non-standard sidecar parts.
    pub fn to_xlsx_bytes(&self) -> Vec<u8> {
        self.to_xlsx_bytes_internal(false)
    }

    /// Opt-in legacy serializer that additionally embeds `xl/xlsx6Metadata.json` alongside standard
    /// OOXML parts for backward compatibility with older snapshots.
    pub fn to_xlsx_bytes_with_legacy_sidecar(&self) -> Vec<u8> {
        self.to_xlsx_bytes_internal(true)
    }

    fn to_xlsx_bytes_internal(&self, include_legacy_sidecar: bool) -> Vec<u8> {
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
        for (&(sid, anchor), spec) in &self.editor_meta.data_tables {
            let s_idx = sid.0 as usize;
            if s_idx < sheet_f_modes.len() {
                sheet_f_modes[s_idx].push((
                    anchor,
                    OoxmlFormulaKind::DataTable {
                        ref_range: spec.ref_range,
                        dt2d: spec.dt2d,
                        dtr: spec.dtr,
                        r1: spec.r1,
                        r2: spec.r2,
                    },
                ));
            }
        }
        let has_dyn = !self.dynamic_anchors.is_empty()
            || sheet_f_modes.iter().any(|v| {
                v.iter()
                    .any(|(_, k)| matches!(k, OoxmlFormulaKind::DynamicArray))
            });
        let mut effective_preserved = self.preserved_parts.clone();
        if include_legacy_sidecar {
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
            || !self.editor_meta.watch_entries.is_empty()
            || !self.editor_meta.sheet_protections.is_empty()
            || !self.editor_meta.data_validations.is_empty()
            || !self.editor_meta.scenarios.is_empty()
            || !self.editor_meta.ignored_errors.is_empty()
            || !self.editor_meta.sheet_outlines.is_empty()
            || self
                .editor_meta
                .print_layouts
                .values()
                .any(|pl| !pl.manual_row_breaks.is_empty() || !pl.manual_col_breaks.is_empty())
            || !self.editor_meta.sparkline_groups.is_empty()
            || !self.editor_meta.charts.is_empty()
            || !self.editor_meta.pivot_tables.is_empty()
            || !self.editor_meta.pivot_slicers.is_empty();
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
        let mut decoded_data_tables = std::collections::BTreeMap::new();
        for (s_idx, modes) in pkg.sheet_formula_modes.into_iter().enumerate() {
            let sid = SheetId(s_idx as u16);
            for (addr, kind) in modes {
                match kind {
                    OoxmlFormulaKind::LegacyScalar => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::LegacyScalar,
                        );
                    }
                    OoxmlFormulaKind::DynamicArray => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::DynamicArray,
                        );
                    }
                    OoxmlFormulaKind::FixedCseArray(r) => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::FixedCseArray(r),
                        );
                    }
                    OoxmlFormulaKind::DataTable {
                        ref_range,
                        dt2d,
                        dtr,
                        r1,
                        r2,
                    } => {
                        decoded_data_tables.insert(
                            (sid, addr),
                            DataTableFormulaSpec {
                                ref_range,
                                dt2d,
                                dtr,
                                r1,
                                r2,
                            },
                        );
                    }
                    _ => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::DynamicArray,
                        );
                    }
                }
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
            editor_meta: EditorMetadata {
                data_tables: decoded_data_tables,
                ..EditorMetadata::default()
            },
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
        let mut decoded_data_tables = std::collections::BTreeMap::new();
        for (s_idx, modes) in pkg.sheet_formula_modes.into_iter().enumerate() {
            let sid = SheetId(s_idx as u16);
            for (addr, kind) in modes {
                match kind {
                    OoxmlFormulaKind::LegacyScalar => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::LegacyScalar,
                        );
                    }
                    OoxmlFormulaKind::DynamicArray => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::DynamicArray,
                        );
                    }
                    OoxmlFormulaKind::FixedCseArray(r) => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::FixedCseArray(r),
                        );
                    }
                    OoxmlFormulaKind::DataTable {
                        ref_range,
                        dt2d,
                        dtr,
                        r1,
                        r2,
                    } => {
                        decoded_data_tables.insert(
                            (sid, addr),
                            DataTableFormulaSpec {
                                ref_range,
                                dt2d,
                                dtr,
                                r1,
                                r2,
                            },
                        );
                    }
                    _ => {
                        formula_modes.insert(
                            addr.pack(sid).without_anchors(),
                            FormulaEvalMode::DynamicArray,
                        );
                    }
                }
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
            editor_meta: EditorMetadata {
                data_tables: decoded_data_tables,
                ..EditorMetadata::default()
            },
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
    let watch_ext_xml = serialize_watch_window_ext_xml(&meta.watch_entries);
    if !wb_prot_xml.is_empty() || !watch_ext_xml.is_empty() {
        if let Some(wb_bytes) = parts.get_mut("xl/workbook.xml") {
            if let Ok(wb_str) = std::str::from_utf8(wb_bytes) {
                let mut patched = wb_str.to_owned();
                if !wb_prot_xml.is_empty() && !patched.contains("<workbookProtection") {
                    if let Some(pos) = patched.find("<sheets") {
                        patched.insert_str(pos, &wb_prot_xml);
                    }
                }
                if !watch_ext_xml.is_empty() && !patched.contains("<watchWindow>") {
                    patched = inject_ext_entry(&patched, "</workbook>", &watch_ext_xml);
                }
                *wb_bytes = patched.into_bytes();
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
        let sheet_scenarios: Vec<&crate::ScenarioSpec> = meta
            .scenarios
            .values()
            .filter(|sc| {
                sc.changing_cells
                    .first()
                    .map(|c| c.sheet == sid)
                    .unwrap_or(s_idx == 0)
            })
            .collect();
        let sc_xml = serialize_scenarios_xml(&sheet_scenarios);
        let ie_xml = meta
            .ignored_errors
            .get(&sid)
            .map(|e| serialize_ignored_errors_xml(e))
            .unwrap_or_default();
        let row_brk_xml = meta
            .print_layouts
            .get(&sid)
            .map(|pl| serialize_row_breaks_xml(&pl.manual_row_breaks))
            .unwrap_or_default();
        let col_brk_xml = meta
            .print_layouts
            .get(&sid)
            .map(|pl| serialize_col_breaks_xml(&pl.manual_col_breaks))
            .unwrap_or_default();
        let spk_ext_xml = meta
            .sparkline_groups
            .get(&sid)
            .map(|g| serialize_sparkline_ext_xml(g))
            .unwrap_or_default();
        let outline_opt = meta.sheet_outlines.get(&sid);

        if sp_xml.is_empty()
            && dv_xml.is_empty()
            && sc_xml.is_empty()
            && ie_xml.is_empty()
            && row_brk_xml.is_empty()
            && col_brk_xml.is_empty()
            && spk_ext_xml.is_empty()
            && outline_opt.is_none()
        {
            continue;
        }
        let sh_path = format!("xl/worksheets/sheet{}.xml", ws_num);
        if let Some(sh_bytes) = parts.get_mut(&sh_path) {
            if let Ok(sh_str) = std::str::from_utf8(sh_bytes) {
                let mut patched = match outline_opt {
                    Some(outline) => apply_outline_to_worksheet_xml(sh_str, outline),
                    None => sh_str.to_owned(),
                };
                if !sp_xml.is_empty() && !patched.contains("<sheetProtection") {
                    if let Some(end_sd) = patched.find("</sheetData>") {
                        let ins = end_sd + "</sheetData>".len();
                        patched.insert_str(ins, &sp_xml);
                    }
                }
                if !sc_xml.is_empty() && !patched.contains("<scenarios") {
                    let ins = patched
                        .find("<dataValidations")
                        .or_else(|| patched.find("<hyperlinks"))
                        .or_else(|| patched.find("<printOptions"))
                        .or_else(|| patched.find("<pageMargins"))
                        .or_else(|| patched.rfind("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &sc_xml);
                }
                if !dv_xml.is_empty() && !patched.contains("<dataValidations") {
                    let ins = patched
                        .find("<hyperlinks")
                        .or_else(|| patched.find("<printOptions"))
                        .or_else(|| patched.find("<pageMargins"))
                        .or_else(|| patched.rfind("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &dv_xml);
                }
                if !row_brk_xml.is_empty() && !patched.contains("<rowBreaks") {
                    let ins = patched
                        .find("<colBreaks")
                        .or_else(|| patched.find("<ignoredErrors"))
                        .or_else(|| patched.find("<drawing"))
                        .or_else(|| patched.find("<tableParts"))
                        .or_else(|| patched.find("<extLst"))
                        .or_else(|| patched.rfind("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &row_brk_xml);
                }
                if !col_brk_xml.is_empty() && !patched.contains("<colBreaks") {
                    let ins = patched
                        .find("<ignoredErrors")
                        .or_else(|| patched.find("<drawing"))
                        .or_else(|| patched.find("<tableParts"))
                        .or_else(|| patched.find("<extLst"))
                        .or_else(|| patched.rfind("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &col_brk_xml);
                }
                if !ie_xml.is_empty() && !patched.contains("<ignoredErrors") {
                    let ins = patched
                        .find("<drawing")
                        .or_else(|| patched.find("<legacyDrawing"))
                        .or_else(|| patched.find("<tableParts"))
                        .or_else(|| patched.find("<extLst"))
                        .or_else(|| patched.rfind("</worksheet>"))
                        .unwrap_or(patched.len());
                    patched.insert_str(ins, &ie_xml);
                }
                if !spk_ext_xml.is_empty() && !patched.contains("sparklineGroups") {
                    patched = inject_ext_entry(&patched, "</worksheet>", &spk_ext_xml);
                }
                *sh_bytes = patched.into_bytes();
            }
        }
    }

    emit_standard_charts_pivots_slicers(&mut parts, meta, sheets);
    Some(xlsx6_ooxml::write_opc_zip(&parts))
}

fn restore_editor_metadata_from_xlsx(
    engine: &mut WorkbookEngine,
    raw_xlsx: &[u8],
    limits: &OoxmlSecurityLimits,
) {
    let existing_data_tables = std::mem::take(&mut engine.editor_meta.data_tables);

    // 1. Parse standard ECMA-376 OOXML metadata from workbook, worksheet, and extension parts
    if let Ok(parts) = xlsx6_ooxml::read_opc_zip_with_limits(raw_xlsx, &limits.zip) {
        if let Some(wb_bytes) = parts.get("xl/workbook.xml") {
            if let Ok(wb_xml) = std::str::from_utf8(wb_bytes) {
                if let Some(wp) = crate::ooxml_extended_io::parse_workbook_protection_xml(wb_xml) {
                    engine.editor_meta.workbook_protection = wp;
                }
                let watches = parse_watch_window_ext_xml(wb_xml);
                if !watches.is_empty() {
                    engine.editor_meta.watch_entries = watches;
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
                        if let Some(sp) =
                            crate::ooxml_extended_io::parse_sheet_protection_xml(sh_xml)
                        {
                            engine.editor_meta.sheet_protections.insert(sid, sp);
                        }
                        for sc in parse_scenarios_xml(sh_xml, sid) {
                            engine.editor_meta.scenarios.insert(sc.name.clone(), sc);
                        }
                        let ies = parse_ignored_errors_xml(sh_xml);
                        if !ies.is_empty() {
                            engine.editor_meta.ignored_errors.insert(sid, ies);
                        }
                        if let Some(outline) = parse_outline_from_worksheet_xml(sh_xml) {
                            engine.editor_meta.sheet_outlines.insert(sid, outline);
                        }
                        if let Some(pl) =
                            parse_print_layout_from_sheet(sh_xml, sid, &engine.defined_name_records)
                        {
                            engine.editor_meta.print_layouts.insert(sid, pl);
                        }
                        let spks = parse_sparkline_groups_ooxml(sh_xml);
                        if !spks.is_empty() {
                            engine.editor_meta.sparkline_groups.insert(sid, spks);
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
        let charts = parse_standard_charts(&parts, &engine.sheets);
        if !charts.is_empty() {
            engine.editor_meta.charts = charts;
        }
        let pivots = parse_standard_pivot_tables(&parts, &engine.sheets);
        if !pivots.is_empty() {
            engine.editor_meta.pivot_tables = pivots;
        }
        for (path, bytes) in &parts {
            if path.starts_with("xl/slicers/slicer") && path.ends_with(".xml") {
                if let Ok(xml) = std::str::from_utf8(bytes) {
                    for sl in parse_slicers_xml(xml) {
                        engine.editor_meta.pivot_slicers.insert(sl.name.clone(), sl);
                    }
                }
            }
        }
    }

    // 2. Legacy compatibility: read xl/xlsx6Metadata.json only if present in an incoming archive
    if let Some(json_bytes) = engine
        .preserved_parts
        .get(crate::json_bridge::XLSX6_METADATA_PART_PATH)
        .cloned()
    {
        if let Ok(json_str) = std::str::from_utf8(&json_bytes) {
            if let Ok(legacy) =
                crate::json_bridge::decode_editor_metadata_json(json_str, &mut engine.styles)
            {
                if engine.editor_meta.custom_named_styles.is_empty() {
                    engine.editor_meta.custom_named_styles = legacy.custom_named_styles;
                }
                if engine.editor_meta.sheet_outlines.is_empty() {
                    engine.editor_meta.sheet_outlines = legacy.sheet_outlines;
                }
                if engine.editor_meta.print_layouts.is_empty() {
                    engine.editor_meta.print_layouts = legacy.print_layouts;
                }
                if engine.editor_meta.row_default_styles.is_empty() {
                    engine.editor_meta.row_default_styles = legacy.row_default_styles;
                }
                if engine.editor_meta.col_default_styles.is_empty() {
                    engine.editor_meta.col_default_styles = legacy.col_default_styles;
                }
                if engine.editor_meta.data_validations.is_empty() {
                    engine.editor_meta.data_validations = legacy.data_validations;
                }
                if engine.editor_meta.cell_notes.is_empty() {
                    engine.editor_meta.cell_notes = legacy.cell_notes;
                }
                if engine.editor_meta.sheet_protections.is_empty() {
                    engine.editor_meta.sheet_protections = legacy.sheet_protections;
                }
                if engine.editor_meta.cell_protection_flags.is_empty() {
                    engine.editor_meta.cell_protection_flags = legacy.cell_protection_flags;
                }
                if !engine.editor_meta.workbook_protection.lock_structure
                    && !engine.editor_meta.workbook_protection.lock_windows
                    && engine
                        .editor_meta
                        .workbook_protection
                        .legacy_password_hash
                        .is_none()
                {
                    engine.editor_meta.workbook_protection = legacy.workbook_protection;
                }
                if engine.editor_meta.scenarios.is_empty() {
                    engine.editor_meta.scenarios = legacy.scenarios;
                }
                if engine.editor_meta.pivot_tables.is_empty() {
                    engine.editor_meta.pivot_tables = legacy.pivot_tables;
                }
                if engine.editor_meta.pivot_slicers.is_empty() {
                    engine.editor_meta.pivot_slicers = legacy.pivot_slicers;
                }
                if engine.editor_meta.sparkline_groups.is_empty() {
                    engine.editor_meta.sparkline_groups = legacy.sparkline_groups;
                }
                if engine.editor_meta.charts.is_empty() {
                    engine.editor_meta.charts = legacy.charts;
                }
            }
        }
    }

    engine.editor_meta.data_tables = existing_data_tables;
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

    #[test]
    fn standard_ooxml_parts_roundtrip_without_private_metadata_sidecar() {
        use crate::{
            ChartKind, ChartSeriesSpec, ChartSpec, LegendPlacement, PivotAxisField,
            PivotSlicerSpec, PivotSource, PivotSummaryFn, PivotTableSpec, PivotValueField,
            ScenarioCellEntry, ScenarioSpec, SparklineGroupSpec, SparklineItemSpec,
        };
        use xlsx6_grid::Sqref;

        let mut wb = WorkbookEngine::new("Model");
        wb.set("Model", "A1", "Region").expect("A1");
        wb.set("Model", "B1", "Sales").expect("B1");
        wb.set("Model", "A2", "North").expect("A2");
        wb.set("Model", "B2", 100.0).expect("B2");
        wb.set("Model", "A3", "South").expect("A3");
        wb.set("Model", "B3", 250.0).expect("B3");
        wb.set("Model", "C2", 10.0).expect("C2");
        wb.set("Model", "C3", 20.0).expect("C3");
        wb.set("Model", "D2", 0.0).expect("D2");

        // 1. Scenarios
        wb.upsert_scenario(ScenarioSpec {
            name: "Upside".to_owned(),
            author: "Analyst".to_owned(),
            comment: "Strong demand".to_owned(),
            locked: true,
            hidden: false,
            changing_cells: vec![ScenarioCellEntry {
                sheet: SheetId(0),
                addr: CellAddr::from_a1("B2").expect("B2"),
                value: CellValue::Number(180.0),
            }],
        })
        .expect("scenario");

        // 2. Data table (<f t="dataTable">)
        wb.register_data_table_formula(
            "Model",
            CellAddr::from_a1("D2").expect("D2"),
            DataTableFormulaSpec {
                ref_range: CellRect::from_a1_range("D2:E3").expect("rect"),
                dt2d: true,
                dtr: false,
                r1: Some(CellAddr::from_a1("B2").expect("B2")),
                r2: Some(CellAddr::from_a1("B3").expect("B3")),
            },
        )
        .expect("dt");

        // 3. Ignored errors
        let mut ie = IgnoredErrorEntry::new(Sqref(vec![CellRect::single(
            CellAddr::from_a1("B2").expect("B2"),
        )]));
        ie.number_stored_as_text = true;
        ie.formula = true;
        wb.add_ignored_error("Model", ie).expect("ignored err");

        // 4. Watch window
        wb.add_watch_entry(WatchWindowEntry {
            sheet_name: "Model".to_owned(),
            addr: CellAddr::from_a1("B3").expect("B3"),
        });

        // 5. Outline + Print layout breaks
        wb.group_rows("Model", 2, 3).expect("group rows");
        wb.set_print_area("Model", Some(CellRect::from_a1_range("A1:E5").expect("pa")))
            .expect("print area");
        wb.editor_meta
            .print_layouts
            .entry(SheetId(0))
            .or_default()
            .manual_row_breaks
            .push(4);

        // 6. Sparklines
        wb.editor_meta.sparkline_groups.insert(
            SheetId(0),
            vec![SparklineGroupSpec::new_line(
                "spk-1",
                vec![SparklineItemSpec {
                    data_sheet: Some("Model".to_owned()),
                    data_rect: CellRect::from_a1_range("B2:B3").expect("r"),
                    location: CellAddr::from_a1("F2").expect("F2"),
                }],
            )],
        );

        // 7. Chart, Pivot, Slicer
        wb.editor_meta.charts.insert(
            "chart-1".to_owned(),
            ChartSpec {
                id: "chart-1".to_owned(),
                title: Some("Sales Chart".to_owned()),
                kind: ChartKind::ColumnClustered,
                anchor_sheet: SheetId(0),
                anchor_rect: CellRect::from_a1_range("H2:M12").expect("r"),
                width_px: 400.0,
                height_px: 260.0,
                x_axis: Default::default(),
                y_axis: Default::default(),
                legend: LegendPlacement::Right,
                series: vec![ChartSeriesSpec {
                    name: "Sales".to_owned(),
                    categories_range: Some((
                        SheetId(0),
                        CellRect::from_a1_range("A2:A3").expect("r"),
                    )),
                    values_range: (SheetId(0), CellRect::from_a1_range("B2:B3").expect("r")),
                    x_values_range: None,
                    color: None,
                    show_data_labels: false,
                    trendline: None,
                }],
            },
        );
        let mut pt = PivotTableSpec::new(
            "PivotSales",
            PivotSource::Range {
                sheet: SheetId(0),
                rect: CellRect::from_a1_range("A1:B3").expect("r"),
            },
            SheetId(0),
            CellAddr::from_a1("A10").expect("A10"),
        );
        pt.row_fields.push(PivotAxisField::new("Region"));
        pt.value_fields
            .push(PivotValueField::new("Sales", PivotSummaryFn::Sum));
        wb.editor_meta
            .pivot_tables
            .insert("PivotSales".to_owned(), pt);
        wb.editor_meta.pivot_slicers.insert(
            "RegionSlicer".to_owned(),
            PivotSlicerSpec {
                name: "RegionSlicer".to_owned(),
                field_name: "Region".to_owned(),
                active_items: None,
                linked_pivots: vec!["PivotSales".to_owned()],
            },
        );

        let bytes = wb.to_xlsx_bytes();
        let parts = xlsx6_ooxml::read_opc_zip(&bytes).expect("zip");
        // Must NOT inject private sidecar by default!
        assert!(
            !parts.contains_key(crate::json_bridge::XLSX6_METADATA_PART_PATH),
            "default to_xlsx_bytes must never inject xl/xlsx6Metadata.json"
        );
        // Must emit standard OOXML parts & XML elements!
        let ws1 = std::str::from_utf8(parts.get("xl/worksheets/sheet1.xml").expect("sheet1"))
            .expect("utf8");
        assert!(ws1.contains("<scenarios"), "missing <scenarios>");
        assert!(
            ws1.contains("t=\"dataTable\""),
            "missing <f t=\"dataTable\">"
        );
        assert!(ws1.contains("<ignoredErrors>"), "missing <ignoredErrors>");
        assert!(ws1.contains("outlineLevel=\"1\""), "missing outlineLevel");
        assert!(ws1.contains("<rowBreaks"), "missing <rowBreaks>");
        assert!(ws1.contains("sparklineGroups"), "missing sparklineGroups");
        assert!(
            parts.contains_key("xl/charts/chart1.xml"),
            "missing chart1.xml"
        );
        assert!(
            parts.contains_key("xl/pivotTables/pivotTable1.xml"),
            "missing pivotTable1.xml"
        );
        assert!(
            parts.contains_key("xl/slicers/slicer1.xml"),
            "missing slicer1.xml"
        );
        let wb_xml = std::str::from_utf8(parts.get("xl/workbook.xml").expect("wb")).expect("utf8");
        assert!(wb_xml.contains("<watchWindow>"), "missing watchWindow ext");

        // Roundtrip reload restores standard OOXML metadata cleanly
        let reloaded = WorkbookEngine::from_xlsx_bytes_cached(&bytes).expect("reload");
        assert_eq!(reloaded.scenarios().len(), 1);
        assert_eq!(reloaded.scenarios()[0].name, "Upside");
        assert_eq!(reloaded.data_table_formulas().len(), 1);
        assert_eq!(reloaded.ignored_errors("Model").expect("ie").len(), 1);
        assert_eq!(reloaded.watch_entries().len(), 1);
        assert_eq!(reloaded.row_outline_level("Model", 2).expect("ol"), 1);
        assert_eq!(
            reloaded
                .editor_meta
                .sparkline_groups
                .get(&SheetId(0))
                .map(Vec::len),
            Some(1)
        );
        assert!(reloaded.editor_meta.pivot_tables.contains_key("PivotSales"));
        assert!(reloaded
            .editor_meta
            .pivot_slicers
            .contains_key("RegionSlicer"));

        // Opt-in legacy sidecar still works when requested and is still readable
        let legacy_bytes = wb.to_xlsx_bytes_with_legacy_sidecar();
        let legacy_parts = xlsx6_ooxml::read_opc_zip(&legacy_bytes).expect("legacy zip");
        assert!(legacy_parts.contains_key(crate::json_bridge::XLSX6_METADATA_PART_PATH));
        let from_legacy =
            WorkbookEngine::from_xlsx_bytes_cached(&legacy_bytes).expect("open legacy");
        assert_eq!(from_legacy.scenarios().len(), 1);
    }
}
