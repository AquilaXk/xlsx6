#![forbid(unsafe_code)]

//! Complete BIFF8 (Excel 97-2003 `.xls`) RPN formula token (`Ptg*`) decompiler,
//! compiler, `EXTERNSHEET`/`SUPBOOK` 3D reference resolver, and `SHRFMLA`
//! shared-formula expander.
//!
//! Reference specification: Microsoft `[MS-XLS]` §2.5.198 (`Rgce` / `Ptg`).
//! Clean-room implementation with zero external dependencies and `#![forbid(unsafe_code)]`.

use std::collections::HashMap;

use xlsx6_grid::{col_to_letters, letters_to_col, EXCEL_MAX_COLS, EXCEL_MAX_ROWS};

mod builtins;
mod codec;
pub use builtins::{
    biff8_error_byte_to_literal, calc_error_to_biff8_byte, decode_biff8_short_string,
    encode_biff8_short_string, lookup_biff8_function_by_index, lookup_biff8_function_by_name,
    BIFF8_BUILTIN_FUNCTIONS,
};
use builtins::{read_f64, read_u16};
pub use codec::{
    compile_formula_to_biff8_rpn, decompile_biff8_rpn, decompile_biff8_tokens,
    parse_biff8_ptg_stream,
};

/// Maximum RPN bytecode length accepted per formula record (Fail-Closed DoS ceiling).
pub const MAX_BIFF8_RGCE_BYTES: usize = 65_536;
/// Maximum RPN operand stack depth during decompilation.
pub const MAX_BIFF8_STACK_DEPTH: usize = 512;

/// BIFF8 formula parsing / compilation errors.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Biff8FormulaError {
    EmptyTokenStream,
    SizeLimitExceeded(usize),
    TruncatedToken { offset: usize, ptg: u8 },
    UnsupportedToken { offset: usize, ptg: u8 },
    StackUnderflow { offset: usize, ptg: u8 },
    StackOverflow { offset: usize },
    TrailingStackItems(usize),
    UnknownFunctionIndex(u16),
    UnknownFunctionName(String),
    FormulaParseError(String),
    OutOfBiff8Bounds { row: u32, col: u16 },
    InvalidExternSheetIndex(u16),
}

impl std::fmt::Display for Biff8FormulaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyTokenStream => write!(f, "BIFF8 formula RPN stream is empty"),
            Self::SizeLimitExceeded(n) => {
                write!(f, "BIFF8 formula RPN stream exceeds ceiling ({n} bytes)")
            }
            Self::TruncatedToken { offset, ptg } => {
                write!(f, "truncated BIFF8 Ptg 0x{ptg:02X} at byte offset {offset}")
            }
            Self::UnsupportedToken { offset, ptg } => {
                write!(
                    f,
                    "unsupported BIFF8 Ptg 0x{ptg:02X} at byte offset {offset}"
                )
            }
            Self::StackUnderflow { offset, ptg } => {
                write!(
                    f,
                    "operand stack underflow for Ptg 0x{ptg:02X} at offset {offset}"
                )
            }
            Self::StackOverflow { offset } => {
                write!(f, "operand stack overflow at byte offset {offset}")
            }
            Self::TrailingStackItems(n) => {
                write!(f, "BIFF8 RPN left {n} items on stack instead of 1")
            }
            Self::UnknownFunctionIndex(idx) => {
                write!(f, "unknown BIFF8 built-in function index {idx}")
            }
            Self::UnknownFunctionName(name) => {
                write!(f, "function '{name}' has no BIFF8 built-in index")
            }
            Self::FormulaParseError(msg) => write!(f, "formula parse error: {msg}"),
            Self::OutOfBiff8Bounds { row, col } => {
                write!(
                    f,
                    "cell (row={row}, col={col}) exceeds BIFF8 65536x256 limits"
                )
            }
            Self::InvalidExternSheetIndex(ixti) => {
                write!(f, "invalid BIFF8 EXTERNSHEET index {ixti}")
            }
        }
    }
}

impl std::error::Error for Biff8FormulaError {}

/// One `XTI` entry from a BIFF8 `EXTERNSHEET` (0x0017) record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Biff8ExternSheetEntry {
    pub supbook_index: u16,
    pub first_sheet: i16,
    pub last_sheet: i16,
}

/// Workbook-level symbol table needed to resolve 3D references (`PtgRef3d`,
/// `PtgArea3d`) and defined names (`PtgName`) inside BIFF8 formulas.
#[derive(Debug, Clone, Default)]
pub struct Biff8FormulaContext {
    pub sheet_names: Vec<String>,
    pub extern_sheets: Vec<Biff8ExternSheetEntry>,
    pub defined_names: Vec<String>,
}

impl Biff8FormulaContext {
    /// Creates a formula context pre-populated with single-sheet `EXTERNSHEET` entries for `sheet_names`.
    pub fn with_sheets(sheet_names: Vec<String>) -> Self {
        let extern_sheets = (0..sheet_names.len())
            .map(|i| Biff8ExternSheetEntry {
                supbook_index: 0,
                first_sheet: i as i16,
                last_sheet: i as i16,
            })
            .collect();
        Self {
            sheet_names,
            extern_sheets,
            defined_names: Vec::new(),
        }
    }

    /// Resolve a BIFF8 `ixti` index into a single sheet name or 3D sheet range (`Sheet1:Sheet3`).
    pub fn resolve_ixti_prefix(&self, ixti: u16) -> Option<String> {
        let entry = self.extern_sheets.get(ixti as usize)?;
        if entry.first_sheet < 0 || entry.last_sheet < 0 {
            return None;
        }
        let first = self.sheet_names.get(entry.first_sheet as usize)?;
        let last = self.sheet_names.get(entry.last_sheet as usize)?;
        if entry.first_sheet == entry.last_sheet {
            Some(quote_biff_sheet_name(first))
        } else {
            let raw = format!("{first}:{last}");
            if needs_quoting(first) || needs_quoting(last) {
                let escaped = raw.replace('\'', "''");
                Some(format!("'{escaped}'"))
            } else {
                Some(raw)
            }
        }
    }

    /// Find or insert an `ixti` entry for a given sheet name (case-insensitive).
    pub fn find_or_add_sheet_ixti(&mut self, sheet_name: &str) -> u16 {
        let idx = if let Some(pos) = self
            .sheet_names
            .iter()
            .position(|s| s.eq_ignore_ascii_case(sheet_name))
        {
            pos as i16
        } else {
            let pos = self.sheet_names.len() as i16;
            self.sheet_names.push(sheet_name.to_owned());
            pos
        };
        if let Some(ixti) = self
            .extern_sheets
            .iter()
            .position(|e| e.supbook_index == 0 && e.first_sheet == idx && e.last_sheet == idx)
        {
            return ixti as u16;
        }
        let ixti = self.extern_sheets.len() as u16;
        self.extern_sheets.push(Biff8ExternSheetEntry {
            supbook_index: 0,
            first_sheet: idx,
            last_sheet: idx,
        });
        ixti
    }
}

fn needs_quoting(name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    let bytes = name.as_bytes();
    if bytes[0].is_ascii_digit() {
        return true;
    }
    name.chars()
        .any(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
}

fn quote_biff_sheet_name(name: &str) -> String {
    if needs_quoting(name) {
        format!("'{}'", name.replace('\'', "''"))
    } else {
        name.to_owned()
    }
}

/// BIFF8 RPN token class bits (bits 5..6 of operand tokens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PtgClass {
    Reference,
    Value,
    Array,
}

impl PtgClass {
    /// Extracts the BIFF8 token class (`Reference`, `Value`, or `Array`) from a `Ptg` opcode byte.
    pub fn from_ptg(ptg: u8) -> Self {
        match ptg & 0x60 {
            0x20 => Self::Reference,
            0x40 => Self::Value,
            _ => Self::Array,
        }
    }

    /// Normalizes a classed `Ptg` opcode byte to its reference-class base code (`0x20..=0x3F`).
    pub fn base_code(ptg: u8) -> u8 {
        if ptg >= 0x20 {
            (ptg & 0x1F) | 0x20
        } else {
            ptg
        }
    }

    /// Combines a base `Ptg` opcode with the target `PtgClass` bits.
    pub fn encode_with_base(base: u8, cls: Self) -> u8 {
        let low = base & 0x1F;
        match cls {
            Self::Reference => 0x20 | low,
            Self::Value => 0x40 | low,
            Self::Array => 0x60 | low,
        }
    }
}

/// Decoded BIFF8 cell coordinate with relative flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Biff8CellRef {
    pub row_raw: u16,
    pub col_raw: u8,
    pub col_relative: bool,
    pub row_relative: bool,
}

impl Biff8CellRef {
    /// Decodes a BIFF8 cell reference from a raw row index and column/flags word.
    pub fn decode(row_u16: u16, grbit_col: u16) -> Self {
        Self {
            row_raw: row_u16,
            col_raw: (grbit_col & 0x00FF) as u8,
            col_relative: (grbit_col & 0x4000) != 0,
            row_relative: (grbit_col & 0x8000) != 0,
        }
    }

    /// Encodes the cell reference as a 4-byte little-endian BIFF8 `(row, grbitCol)` payload.
    pub fn encode_bytes(&self) -> [u8; 4] {
        let mut grbit = self.col_raw as u16;
        if self.col_relative {
            grbit |= 0x4000;
        }
        if self.row_relative {
            grbit |= 0x8000;
        }
        let r = self.row_raw.to_le_bytes();
        let c = grbit.to_le_bytes();
        [r[0], r[1], c[0], c[1]]
    }

    /// Format as absolute/relative A1 string. When `is_offset_relative` is true
    /// (`PtgRefN`/`PtgAreaN` inside shared formulas), relative components are
    /// signed offsets from `(base_row_0, base_col_0)`.
    pub fn format_a1(&self, base_row_0: u32, base_col_0: u16, is_offset_relative: bool) -> String {
        let abs_row_0: u32 = if is_offset_relative && self.row_relative {
            let signed = self.row_raw as i16 as i32;
            (base_row_0 as i32 + signed).rem_euclid(65_536) as u32
        } else {
            self.row_raw as u32
        };
        let abs_col_0: u16 = if is_offset_relative && self.col_relative {
            let signed = self.col_raw as i8 as i32;
            (base_col_0 as i32 + signed).rem_euclid(256) as u16
        } else {
            self.col_raw as u16
        };
        let col_str = col_to_letters(abs_col_0 + 1);
        let row_1 = abs_row_0 + 1;
        let col_dollar = if self.col_relative { "" } else { "$" };
        let row_dollar = if self.row_relative { "" } else { "$" };
        format!("{col_dollar}{col_str}{row_dollar}{row_1}")
    }
}

/// Decoded BIFF8 rectangular area reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Biff8AreaRef {
    pub first: Biff8CellRef,
    pub last: Biff8CellRef,
}

impl Biff8AreaRef {
    /// Decodes a BIFF8 rectangular area reference from raw start/end row and column words.
    pub fn decode(r1: u16, r2: u16, c1: u16, c2: u16) -> Self {
        Self {
            first: Biff8CellRef::decode(r1, c1),
            last: Biff8CellRef::decode(r2, c2),
        }
    }

    /// Encodes the area reference as an 8-byte little-endian BIFF8 `(rwFirst, rwLast, colFirst, colLast)` payload.
    pub fn encode_bytes(&self) -> [u8; 8] {
        let mut c1 = self.first.col_raw as u16;
        if self.first.col_relative {
            c1 |= 0x4000;
        }
        if self.first.row_relative {
            c1 |= 0x8000;
        }
        let mut c2 = self.last.col_raw as u16;
        if self.last.col_relative {
            c2 |= 0x4000;
        }
        if self.last.row_relative {
            c2 |= 0x8000;
        }
        let mut out = [0u8; 8];
        out[0..2].copy_from_slice(&self.first.row_raw.to_le_bytes());
        out[2..4].copy_from_slice(&self.last.row_raw.to_le_bytes());
        out[4..6].copy_from_slice(&c1.to_le_bytes());
        out[6..8].copy_from_slice(&c2.to_le_bytes());
        out
    }

    /// Formats the area reference as an A1 range string (`first:last`), resolving relative offsets when enabled.
    pub fn format_a1(&self, base_row_0: u32, base_col_0: u16, is_offset_relative: bool) -> String {
        format!(
            "{}:{}",
            self.first
                .format_a1(base_row_0, base_col_0, is_offset_relative),
            self.last
                .format_a1(base_row_0, base_col_0, is_offset_relative)
        )
    }
}

/// Decoded structured BIFF8 RPN token (`Ptg`).
#[derive(Debug, Clone, PartialEq)]
pub enum Biff8Ptg {
    Exp {
        row: u16,
        col: u16,
    },
    Tbl {
        row: u16,
        col: u16,
    },
    Add,
    Sub,
    Mul,
    Div,
    Power,
    Concat,
    Lt,
    Le,
    Eq,
    Ge,
    Gt,
    Ne,
    Isect,
    List,
    Range,
    UPlus,
    UMinus,
    Percent,
    Paren,
    MissArg,
    Str(String),
    AttrSum,
    AttrVolatile,
    AttrSkip {
        flags: u8,
        data: u16,
    },
    AttrSpace {
        space_type: u8,
        count: u8,
    },
    Err(u8),
    Bool(bool),
    Int(u16),
    Num(f64),
    Array {
        cls: PtgClass,
        cols: u8,
        rows: u16,
    },
    Func {
        cls: PtgClass,
        func_idx: u16,
    },
    FuncVar {
        cls: PtgClass,
        argc: u8,
        func_idx: u16,
    },
    Name {
        cls: PtgClass,
        name_idx: u16,
    },
    Ref {
        cls: PtgClass,
        cell: Biff8CellRef,
    },
    Area {
        cls: PtgClass,
        area: Biff8AreaRef,
    },
    MemArea {
        cls: PtgClass,
        cce: u16,
    },
    MemErr {
        cls: PtgClass,
        cce: u16,
    },
    MemNoMem {
        cls: PtgClass,
        cce: u16,
    },
    MemFunc {
        cls: PtgClass,
        cce: u16,
    },
    RefErr {
        cls: PtgClass,
    },
    AreaErr {
        cls: PtgClass,
    },
    RefN {
        cls: PtgClass,
        cell: Biff8CellRef,
    },
    AreaN {
        cls: PtgClass,
        area: Biff8AreaRef,
    },
    NameX {
        cls: PtgClass,
        ixti: u16,
        name_idx: u16,
    },
    Ref3d {
        cls: PtgClass,
        ixti: u16,
        cell: Biff8CellRef,
    },
    Area3d {
        cls: PtgClass,
        ixti: u16,
        area: Biff8AreaRef,
    },
    RefErr3d {
        cls: PtgClass,
        ixti: u16,
    },
    AreaErr3d {
        cls: PtgClass,
        ixti: u16,
    },
}

/// BIFF8 built-in function metadata entry (`[MS-XLS]` §2.5.98 `Ftab`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Biff8FunctionEntry {
    pub index: u16,
    pub name: &'static str,
    pub min_args: u8,
    pub max_args: u8,
}

impl Biff8FunctionEntry {
    /// Creates a BIFF8 built-in function entry with a fixed argument count.
    pub const fn fixed(index: u16, name: &'static str, args: u8) -> Self {
        Self {
            index,
            name,
            min_args: args,
            max_args: args,
        }
    }

    /// Creates a BIFF8 built-in function entry accepting a variable number of arguments (`min_args..=max_args`).
    pub const fn var(index: u16, name: &'static str, min_args: u8, max_args: u8) -> Self {
        Self {
            index,
            name,
            min_args,
            max_args,
        }
    }
}

/// Shared formula definition from a BIFF8 `SHRFMLA` (0x04BC) record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Biff8SharedFormula {
    pub first_row: u16,
    pub last_row: u16,
    pub first_col: u8,
    pub last_col: u8,
    pub rgce: Vec<u8>,
}

/// Registry of `SHRFMLA` records indexed by their anchor `(first_row, first_col)`.
#[derive(Debug, Default, Clone)]
pub struct Biff8SharedFormulaTable {
    by_anchor: HashMap<(u16, u8), Biff8SharedFormula>,
}

impl Biff8SharedFormulaTable {
    /// Parses a BIFF8 `SHRFMLA` record payload and registers it under its anchor cell.
    pub fn parse_and_insert(&mut self, payload: &[u8]) -> Result<(), Biff8FormulaError> {
        if payload.len() < 10 {
            return Err(Biff8FormulaError::TruncatedToken {
                offset: 0,
                ptg: 0x01,
            });
        }
        let first_row = read_u16(payload, 0).unwrap_or(0);
        let last_row = read_u16(payload, 2).unwrap_or(0);
        let first_col = payload[4];
        let last_col = payload[5];
        let cce = read_u16(payload, 8).unwrap_or(0) as usize;
        if payload.len() < 10 + cce {
            return Err(Biff8FormulaError::TruncatedToken {
                offset: 10,
                ptg: 0x01,
            });
        }
        let rgce = payload[10..10 + cce].to_vec();
        self.by_anchor.insert(
            (first_row, first_col),
            Biff8SharedFormula {
                first_row,
                last_row,
                first_col,
                last_col,
                rgce,
            },
        );
        Ok(())
    }

    /// Resolve a cell's BIFF8 formula `rgce` (following `PtgExp` into `SHRFMLA` if needed).
    pub fn decompile_cell_formula(
        &self,
        rgce: &[u8],
        cell_row_0: u32,
        cell_col_0: u16,
        ctx: &Biff8FormulaContext,
    ) -> Result<String, Biff8FormulaError> {
        let tokens = parse_biff8_ptg_stream(rgce)?;
        if let Some(Biff8Ptg::Exp { row, col }) = tokens.first() {
            if let Some(shared) = self.by_anchor.get(&(*row, *col as u8)) {
                return decompile_biff8_rpn(&shared.rgce, cell_row_0, cell_col_0, ctx);
            }
        }
        decompile_biff8_tokens(&tokens, cell_row_0, cell_col_0, ctx)
    }
}

/// Extract `EXTERNSHEET` (0x0017) entries from a raw BIFF8 Workbook stream.
pub fn parse_biff8_externsheet_payload(payload: &[u8]) -> Vec<Biff8ExternSheetEntry> {
    let count = read_u16(payload, 0).unwrap_or(0) as usize;
    let mut out = Vec::with_capacity(count.min(4096));
    for i in 0..count {
        let base = 2 + i * 6;
        if base + 6 > payload.len() {
            break;
        }
        let supbook_index = read_u16(payload, base).unwrap_or(0);
        let first_sheet = read_u16(payload, base + 2).unwrap_or(0) as i16;
        let last_sheet = read_u16(payload, base + 4).unwrap_or(0) as i16;
        out.push(Biff8ExternSheetEntry {
            supbook_index,
            first_sheet,
            last_sheet,
        });
    }
    out
}

/// Serialize `Biff8ExternSheetEntry` list into a BIFF8 `EXTERNSHEET` (0x0017) record payload.
pub fn encode_biff8_externsheet_payload(entries: &[Biff8ExternSheetEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + entries.len() * 6);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for e in entries {
        out.extend_from_slice(&e.supbook_index.to_le_bytes());
        out.extend_from_slice(&(e.first_sheet as u16).to_le_bytes());
        out.extend_from_slice(&(e.last_sheet as u16).to_le_bytes());
    }
    out
}

/// Build a BIFF8 `FORMULA` (0x0006) record payload with cached numeric/bool/error value and RPN bytes.
pub fn encode_biff8_formula_record_payload(
    row_0: u16,
    col_0: u16,
    xf_index: u16,
    cached: &xlsx6_grid::CellValue,
    rgce: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(22 + rgce.len());
    out.extend_from_slice(&row_0.to_le_bytes());
    out.extend_from_slice(&col_0.to_le_bytes());
    out.extend_from_slice(&xf_index.to_le_bytes());
    let mut val_bytes = [0u8; 8];
    match cached {
        xlsx6_grid::CellValue::Number(n) => {
            val_bytes.copy_from_slice(&n.to_le_bytes());
        }
        xlsx6_grid::CellValue::Bool(b) => {
            val_bytes[0] = 0x01;
            val_bytes[2] = u8::from(*b);
            val_bytes[6] = 0xFF;
            val_bytes[7] = 0xFF;
        }
        xlsx6_grid::CellValue::Error(e) => {
            val_bytes[0] = 0x02;
            val_bytes[2] = calc_error_to_biff8_byte(*e);
            val_bytes[6] = 0xFF;
            val_bytes[7] = 0xFF;
        }
        xlsx6_grid::CellValue::Blank => {
            val_bytes[0] = 0x03;
            val_bytes[6] = 0xFF;
            val_bytes[7] = 0xFF;
        }
        xlsx6_grid::CellValue::Text(_) => {
            // 0x00 indicates a STRING (0x0207) record immediately follows FORMULA
            val_bytes[0] = 0x00;
            val_bytes[6] = 0xFF;
            val_bytes[7] = 0xFF;
        }
    }
    out.extend_from_slice(&val_bytes);
    // grbit = 0x0003 (recalc on load + always calc disabled -> clean cached)
    out.extend_from_slice(&0x0000u16.to_le_bytes());
    // chn (4 reserved bytes)
    out.extend_from_slice(&0u32.to_le_bytes());
    // cce (length of rgce)
    out.extend_from_slice(&(rgce.len() as u16).to_le_bytes());
    out.extend_from_slice(rgce);
    out
}

/// Validate that a column letter / row number pair fits within BIFF8 or OOXML bounds.
pub fn validate_biff8_a1_ref(a1: &str) -> Result<(u32, u16), Biff8FormulaError> {
    let trimmed = a1.trim().replace('$', "");
    let split = trimmed
        .find(|c: char| c.is_ascii_digit())
        .ok_or_else(|| Biff8FormulaError::FormulaParseError(format!("bad cell ref: {a1}")))?;
    let col = letters_to_col(&trimmed[..split])
        .map_err(|_| Biff8FormulaError::FormulaParseError(format!("bad col: {a1}")))?;
    let row: u32 = trimmed[split..]
        .parse()
        .map_err(|_| Biff8FormulaError::FormulaParseError(format!("bad row: {a1}")))?;
    if row == 0 || row > EXCEL_MAX_ROWS || col == 0 || col > EXCEL_MAX_COLS {
        return Err(Biff8FormulaError::OutOfBiff8Bounds { row, col });
    }
    if row > 65_536 || col > 256 {
        return Err(Biff8FormulaError::OutOfBiff8Bounds { row, col });
    }
    Ok((row, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_arithmetic_and_functions_rpn() {
        let mut ctx = Biff8FormulaContext::with_sheets(vec!["Sheet1".into(), "Data 2026".into()]);
        let cases = [
            "=1+2*3",
            "=SUM(A1:A10)",
            "=IF(A1>10,\"High\",\"Low\")",
            "=VLOOKUP(B2,$A$1:$D$20,3,FALSE)",
            "=ROUND(AVERAGE(Sheet1!B2:B15)*1.15,2)",
            "='Data 2026'!$C$5+MAX(A1:C10)",
            "=(A1+B1)^2/100%",
        ];
        for f in cases {
            let rpn = compile_formula_to_biff8_rpn(f, &mut ctx).expect("compile");
            let decoded = decompile_biff8_rpn(&rpn, 0, 0, &ctx).expect("decompile");
            assert_eq!(decoded, f, "mismatch for {f}");
        }
    }

    #[test]
    fn shared_formula_relative_offsets_expand_per_cell() {
        let ctx = Biff8FormulaContext::with_sheets(vec!["Sheet1".into()]);
        // Shared formula at C1 (row=0, col=2): =A1+B1 using PtgRefN offsets (row=0, col=-2) + (row=0, col=-1)
        let mut rgce = Vec::new();
        // PtgRefN (0x4C) row=0 (rel), col=-2 (0xFE | 0xC000)
        rgce.push(0x4C);
        rgce.extend_from_slice(&0u16.to_le_bytes());
        rgce.extend_from_slice(&(0xC000u16 | 0x00FEu16).to_le_bytes());
        // PtgRefN (0x4C) row=0 (rel), col=-1 (0xFF | 0xC000)
        rgce.push(0x4C);
        rgce.extend_from_slice(&0u16.to_le_bytes());
        rgce.extend_from_slice(&(0xC000u16 | 0x00FFu16).to_le_bytes());
        rgce.push(0x03); // PtgAdd

        let mut payload = Vec::new();
        payload.extend_from_slice(&0u16.to_le_bytes()); // first_row
        payload.extend_from_slice(&9u16.to_le_bytes()); // last_row
        payload.push(2); // first_col = C
        payload.push(2); // last_col = C
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&(rgce.len() as u16).to_le_bytes());
        payload.extend_from_slice(&rgce);

        let mut table = Biff8SharedFormulaTable::default();
        table.parse_and_insert(&payload).expect("insert shrfmla");

        // Cell C5 (row_0 = 4, col_0 = 2) points to PtgExp(0, 2)
        let exp_rgce = [0x01, 0x00, 0x00, 0x02, 0x00];
        let f_c5 = table
            .decompile_cell_formula(&exp_rgce, 4, 2, &ctx)
            .expect("decompile C5");
        assert_eq!(f_c5, "=A5+B5");
    }

    #[test]
    fn fail_closed_on_truncated_or_oversized_rgce() {
        let ctx = Biff8FormulaContext::default();
        assert!(decompile_biff8_rpn(&[], 0, 0, &ctx).is_err());
        assert!(decompile_biff8_rpn(&[0x1F, 1, 2, 3], 0, 0, &ctx).is_err());
        let huge = vec![0x16u8; MAX_BIFF8_RGCE_BYTES + 1];
        assert!(matches!(
            parse_biff8_ptg_stream(&huge),
            Err(Biff8FormulaError::SizeLimitExceeded(_))
        ));
    }

    #[test]
    fn externsheet_roundtrip_and_function_table_sorted() {
        for win in BIFF8_BUILTIN_FUNCTIONS.windows(2) {
            assert!(
                win[0].index < win[1].index,
                "BIFF8_BUILTIN_FUNCTIONS must be strictly sorted for binary search: {} >= {}",
                win[0].index,
                win[1].index
            );
        }
        let entries = vec![
            Biff8ExternSheetEntry {
                supbook_index: 0,
                first_sheet: 0,
                last_sheet: 0,
            },
            Biff8ExternSheetEntry {
                supbook_index: 0,
                first_sheet: 0,
                last_sheet: 2,
            },
        ];
        let bytes = encode_biff8_externsheet_payload(&entries);
        let decoded = parse_biff8_externsheet_payload(&bytes);
        assert_eq!(decoded, entries);
    }
}
