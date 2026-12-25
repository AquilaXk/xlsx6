#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

//! Complete BIFF8 (Excel 97-2003 `.xls`) RPN formula token (`Ptg*`) decompiler,
//! compiler, `EXTERNSHEET`/`SUPBOOK` 3D reference resolver, and `SHRFMLA`
//! shared-formula expander.
//!
//! Reference specification: Microsoft `[MS-XLS]` §2.5.198 (`Rgce` / `Ptg`).
//! Clean-room implementation with zero external dependencies and `#![forbid(unsafe_code)]`.

use std::collections::HashMap;
use std::fmt::Write;

use xlsx6_formula::{parse_formula, BinOp, Expr, SheetQual};
use xlsx6_grid::{
    col_to_letters, letters_to_col, AnchorAddr, CalcError, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

/// Maximum RPN bytecode length accepted per formula record (Fail-Closed DoS ceiling).
pub const MAX_BIFF8_RGCE_BYTES: usize = 65_536;
/// Maximum RPN operand stack depth during decompilation.
pub const MAX_BIFF8_STACK_DEPTH: usize = 512;

/// BIFF8 formula parsing / compilation errors.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    pub fn from_ptg(ptg: u8) -> Self {
        match ptg & 0x60 {
            0x20 => Self::Reference,
            0x40 => Self::Value,
            _ => Self::Array,
        }
    }

    pub fn base_code(ptg: u8) -> u8 {
        if ptg >= 0x20 {
            (ptg & 0x1F) | 0x20
        } else {
            ptg
        }
    }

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
    pub fn decode(row_u16: u16, grbit_col: u16) -> Self {
        Self {
            row_raw: row_u16,
            col_raw: (grbit_col & 0x00FF) as u8,
            col_relative: (grbit_col & 0x4000) != 0,
            row_relative: (grbit_col & 0x8000) != 0,
        }
    }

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
    pub fn decode(r1: u16, r2: u16, c1: u16, c2: u16) -> Self {
        Self {
            first: Biff8CellRef::decode(r1, c1),
            last: Biff8CellRef::decode(r2, c2),
        }
    }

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
    pub const fn fixed(index: u16, name: &'static str, args: u8) -> Self {
        Self {
            index,
            name,
            min_args: args,
            max_args: args,
        }
    }

    pub const fn var(index: u16, name: &'static str, min_args: u8, max_args: u8) -> Self {
        Self {
            index,
            name,
            min_args,
            max_args,
        }
    }
}

/// Standard Excel BIFF8 built-in function table (`Ftab` indices 0..=367).
pub const BIFF8_BUILTIN_FUNCTIONS: &[Biff8FunctionEntry] = &[
    Biff8FunctionEntry::var(0, "COUNT", 1, 30),
    Biff8FunctionEntry::var(1, "IF", 2, 3),
    Biff8FunctionEntry::fixed(2, "ISNA", 1),
    Biff8FunctionEntry::fixed(3, "ISERROR", 1),
    Biff8FunctionEntry::var(4, "SUM", 1, 30),
    Biff8FunctionEntry::var(5, "AVERAGE", 1, 30),
    Biff8FunctionEntry::var(6, "MIN", 1, 30),
    Biff8FunctionEntry::var(7, "MAX", 1, 30),
    Biff8FunctionEntry::var(8, "ROW", 0, 1),
    Biff8FunctionEntry::var(9, "COLUMN", 0, 1),
    Biff8FunctionEntry::fixed(10, "NA", 0),
    Biff8FunctionEntry::var(11, "NPV", 2, 30),
    Biff8FunctionEntry::var(12, "STDEV", 1, 30),
    Biff8FunctionEntry::var(13, "DOLLAR", 1, 2),
    Biff8FunctionEntry::var(14, "FIXED", 1, 3),
    Biff8FunctionEntry::fixed(15, "SIN", 1),
    Biff8FunctionEntry::fixed(16, "COS", 1),
    Biff8FunctionEntry::fixed(17, "TAN", 1),
    Biff8FunctionEntry::fixed(18, "ATAN", 1),
    Biff8FunctionEntry::fixed(19, "PI", 0),
    Biff8FunctionEntry::fixed(20, "SQRT", 1),
    Biff8FunctionEntry::fixed(21, "EXP", 1),
    Biff8FunctionEntry::fixed(22, "LN", 1),
    Biff8FunctionEntry::fixed(23, "LOG10", 1),
    Biff8FunctionEntry::fixed(24, "ABS", 1),
    Biff8FunctionEntry::fixed(25, "INT", 1),
    Biff8FunctionEntry::fixed(26, "SIGN", 1),
    Biff8FunctionEntry::fixed(27, "ROUND", 2),
    Biff8FunctionEntry::var(28, "LOOKUP", 2, 3),
    Biff8FunctionEntry::var(29, "INDEX", 2, 4),
    Biff8FunctionEntry::fixed(30, "REPT", 2),
    Biff8FunctionEntry::fixed(31, "MID", 3),
    Biff8FunctionEntry::fixed(32, "LEN", 1),
    Biff8FunctionEntry::fixed(33, "VALUE", 1),
    Biff8FunctionEntry::fixed(34, "TRUE", 0),
    Biff8FunctionEntry::fixed(35, "FALSE", 0),
    Biff8FunctionEntry::var(36, "AND", 1, 30),
    Biff8FunctionEntry::var(37, "OR", 1, 30),
    Biff8FunctionEntry::fixed(38, "NOT", 1),
    Biff8FunctionEntry::fixed(39, "MOD", 2),
    Biff8FunctionEntry::fixed(40, "DCOUNT", 3),
    Biff8FunctionEntry::fixed(41, "DSUM", 3),
    Biff8FunctionEntry::fixed(42, "DAVERAGE", 3),
    Biff8FunctionEntry::fixed(43, "DMIN", 3),
    Biff8FunctionEntry::fixed(44, "DMAX", 3),
    Biff8FunctionEntry::fixed(45, "DSTDEV", 3),
    Biff8FunctionEntry::var(46, "VAR", 1, 30),
    Biff8FunctionEntry::fixed(47, "DVAR", 3),
    Biff8FunctionEntry::fixed(48, "TEXT", 2),
    Biff8FunctionEntry::var(49, "LINEST", 1, 4),
    Biff8FunctionEntry::var(50, "TREND", 1, 4),
    Biff8FunctionEntry::var(51, "LOGEST", 1, 4),
    Biff8FunctionEntry::var(52, "GROWTH", 1, 4),
    Biff8FunctionEntry::var(56, "PV", 3, 5),
    Biff8FunctionEntry::var(57, "FV", 3, 5),
    Biff8FunctionEntry::var(58, "NPER", 3, 5),
    Biff8FunctionEntry::var(59, "PMT", 3, 5),
    Biff8FunctionEntry::var(60, "RATE", 3, 6),
    Biff8FunctionEntry::fixed(61, "MIRR", 3),
    Biff8FunctionEntry::var(62, "IRR", 1, 2),
    Biff8FunctionEntry::fixed(63, "RAND", 0),
    Biff8FunctionEntry::var(64, "MATCH", 2, 3),
    Biff8FunctionEntry::fixed(65, "DATE", 3),
    Biff8FunctionEntry::fixed(66, "TIME", 3),
    Biff8FunctionEntry::fixed(67, "DAY", 1),
    Biff8FunctionEntry::fixed(68, "MONTH", 1),
    Biff8FunctionEntry::fixed(69, "YEAR", 1),
    Biff8FunctionEntry::var(70, "WEEKDAY", 1, 2),
    Biff8FunctionEntry::fixed(71, "HOUR", 1),
    Biff8FunctionEntry::fixed(72, "MINUTE", 1),
    Biff8FunctionEntry::fixed(73, "SECOND", 1),
    Biff8FunctionEntry::fixed(74, "NOW", 0),
    Biff8FunctionEntry::fixed(75, "AREAS", 1),
    Biff8FunctionEntry::fixed(76, "ROWS", 1),
    Biff8FunctionEntry::fixed(77, "COLUMNS", 1),
    Biff8FunctionEntry::var(78, "OFFSET", 3, 5),
    Biff8FunctionEntry::var(82, "SEARCH", 2, 3),
    Biff8FunctionEntry::fixed(83, "TRANSPOSE", 1),
    Biff8FunctionEntry::fixed(86, "TYPE", 1),
    Biff8FunctionEntry::fixed(97, "ATAN2", 2),
    Biff8FunctionEntry::fixed(98, "ASIN", 1),
    Biff8FunctionEntry::fixed(99, "ACOS", 1),
    Biff8FunctionEntry::var(100, "CHOOSE", 2, 30),
    Biff8FunctionEntry::var(101, "HLOOKUP", 3, 4),
    Biff8FunctionEntry::var(102, "VLOOKUP", 3, 4),
    Biff8FunctionEntry::fixed(105, "ISREF", 1),
    Biff8FunctionEntry::var(109, "LOG", 1, 2),
    Biff8FunctionEntry::fixed(111, "CHAR", 1),
    Biff8FunctionEntry::fixed(112, "LOWER", 1),
    Biff8FunctionEntry::fixed(113, "UPPER", 1),
    Biff8FunctionEntry::fixed(114, "PROPER", 1),
    Biff8FunctionEntry::var(115, "LEFT", 1, 2),
    Biff8FunctionEntry::var(116, "RIGHT", 1, 2),
    Biff8FunctionEntry::fixed(117, "EXACT", 2),
    Biff8FunctionEntry::fixed(118, "TRIM", 1),
    Biff8FunctionEntry::fixed(119, "REPLACE", 4),
    Biff8FunctionEntry::var(120, "SUBSTITUTE", 3, 4),
    Biff8FunctionEntry::fixed(121, "CODE", 1),
    Biff8FunctionEntry::var(124, "FIND", 2, 3),
    Biff8FunctionEntry::var(125, "CELL", 1, 2),
    Biff8FunctionEntry::fixed(126, "ISERR", 1),
    Biff8FunctionEntry::fixed(127, "ISTEXT", 1),
    Biff8FunctionEntry::fixed(128, "ISNUMBER", 1),
    Biff8FunctionEntry::fixed(129, "ISBLANK", 1),
    Biff8FunctionEntry::fixed(130, "T", 1),
    Biff8FunctionEntry::fixed(131, "N", 1),
    Biff8FunctionEntry::fixed(140, "DATEVALUE", 1),
    Biff8FunctionEntry::fixed(141, "TIMEVALUE", 1),
    Biff8FunctionEntry::fixed(142, "SLN", 3),
    Biff8FunctionEntry::fixed(143, "SYD", 4),
    Biff8FunctionEntry::var(144, "DDB", 4, 5),
    Biff8FunctionEntry::var(148, "INDIRECT", 1, 2),
    Biff8FunctionEntry::fixed(162, "CLEAN", 1),
    Biff8FunctionEntry::fixed(163, "MDETERM", 1),
    Biff8FunctionEntry::fixed(164, "MINVERSE", 1),
    Biff8FunctionEntry::fixed(165, "MMULT", 2),
    Biff8FunctionEntry::var(167, "IPMT", 4, 6),
    Biff8FunctionEntry::var(168, "PPMT", 4, 6),
    Biff8FunctionEntry::var(169, "COUNTA", 1, 30),
    Biff8FunctionEntry::var(183, "PRODUCT", 1, 30),
    Biff8FunctionEntry::fixed(184, "FACT", 1),
    Biff8FunctionEntry::fixed(189, "DPRODUCT", 3),
    Biff8FunctionEntry::fixed(190, "ISNONTEXT", 1),
    Biff8FunctionEntry::var(193, "STDEVP", 1, 30),
    Biff8FunctionEntry::var(194, "VARP", 1, 30),
    Biff8FunctionEntry::fixed(195, "DSTDEVP", 3),
    Biff8FunctionEntry::fixed(196, "DVARP", 3),
    Biff8FunctionEntry::var(197, "TRUNC", 1, 2),
    Biff8FunctionEntry::fixed(198, "ISLOGICAL", 1),
    Biff8FunctionEntry::fixed(199, "DCOUNTA", 3),
    Biff8FunctionEntry::var(204, "USDOLLAR", 1, 2),
    Biff8FunctionEntry::var(205, "FINDB", 2, 3),
    Biff8FunctionEntry::var(206, "SEARCHB", 2, 3),
    Biff8FunctionEntry::fixed(207, "REPLACEB", 4),
    Biff8FunctionEntry::var(208, "LEFTB", 1, 2),
    Biff8FunctionEntry::var(209, "RIGHTB", 1, 2),
    Biff8FunctionEntry::fixed(210, "MIDB", 3),
    Biff8FunctionEntry::fixed(211, "LENB", 1),
    Biff8FunctionEntry::fixed(212, "ROUNDUP", 2),
    Biff8FunctionEntry::fixed(213, "ROUNDDOWN", 2),
    Biff8FunctionEntry::fixed(214, "ASC", 1),
    Biff8FunctionEntry::fixed(215, "DBCS", 1),
    Biff8FunctionEntry::var(216, "RANK", 2, 3),
    Biff8FunctionEntry::var(219, "ADDRESS", 2, 5),
    Biff8FunctionEntry::var(220, "DAYS360", 2, 3),
    Biff8FunctionEntry::fixed(221, "TODAY", 0),
    Biff8FunctionEntry::var(222, "VDB", 5, 7),
    Biff8FunctionEntry::var(227, "MEDIAN", 1, 30),
    Biff8FunctionEntry::var(228, "SUMPRODUCT", 1, 30),
    Biff8FunctionEntry::fixed(229, "SINH", 1),
    Biff8FunctionEntry::fixed(230, "COSH", 1),
    Biff8FunctionEntry::fixed(231, "TANH", 1),
    Biff8FunctionEntry::fixed(232, "ASINH", 1),
    Biff8FunctionEntry::fixed(233, "ACOSH", 1),
    Biff8FunctionEntry::fixed(234, "ATANH", 1),
    Biff8FunctionEntry::fixed(235, "DGET", 3),
    Biff8FunctionEntry::fixed(244, "INFO", 1),
    Biff8FunctionEntry::var(247, "DB", 4, 5),
    Biff8FunctionEntry::fixed(252, "FREQUENCY", 2),
    Biff8FunctionEntry::fixed(261, "ERROR.TYPE", 1),
    Biff8FunctionEntry::var(269, "AVEDEV", 1, 30),
    Biff8FunctionEntry::var(270, "BETADIST", 3, 5),
    Biff8FunctionEntry::fixed(271, "GAMMALN", 1),
    Biff8FunctionEntry::var(272, "BETAINV", 3, 5),
    Biff8FunctionEntry::fixed(273, "BINOMDIST", 4),
    Biff8FunctionEntry::fixed(274, "CHIDIST", 2),
    Biff8FunctionEntry::fixed(275, "CHIINV", 2),
    Biff8FunctionEntry::fixed(276, "COMBIN", 2),
    Biff8FunctionEntry::fixed(277, "CONFIDENCE", 3),
    Biff8FunctionEntry::fixed(278, "CRITBINOM", 3),
    Biff8FunctionEntry::fixed(279, "EVEN", 1),
    Biff8FunctionEntry::fixed(280, "EXPONDIST", 3),
    Biff8FunctionEntry::fixed(281, "FDIST", 3),
    Biff8FunctionEntry::fixed(282, "FINV", 3),
    Biff8FunctionEntry::fixed(283, "FISHER", 1),
    Biff8FunctionEntry::fixed(284, "FISHERINV", 1),
    Biff8FunctionEntry::fixed(285, "FLOOR", 2),
    Biff8FunctionEntry::fixed(286, "GAMMADIST", 4),
    Biff8FunctionEntry::fixed(287, "GAMMAINV", 3),
    Biff8FunctionEntry::fixed(288, "CEILING", 2),
    Biff8FunctionEntry::fixed(289, "HYPGEOMDIST", 4),
    Biff8FunctionEntry::fixed(290, "LOGNORMDIST", 3),
    Biff8FunctionEntry::fixed(291, "LOGINV", 3),
    Biff8FunctionEntry::fixed(292, "NEGBINOMDIST", 3),
    Biff8FunctionEntry::fixed(293, "NORMDIST", 4),
    Biff8FunctionEntry::fixed(294, "NORMSDIST", 1),
    Biff8FunctionEntry::fixed(295, "NORMINV", 3),
    Biff8FunctionEntry::fixed(296, "NORMSINV", 1),
    Biff8FunctionEntry::fixed(297, "STANDARDIZE", 3),
    Biff8FunctionEntry::fixed(298, "ODD", 1),
    Biff8FunctionEntry::fixed(299, "PERMUT", 2),
    Biff8FunctionEntry::fixed(300, "POISSON", 3),
    Biff8FunctionEntry::fixed(301, "TDIST", 3),
    Biff8FunctionEntry::fixed(302, "WEIBULL", 4),
    Biff8FunctionEntry::fixed(303, "SUMXMY2", 2),
    Biff8FunctionEntry::fixed(304, "SUMX2MY2", 2),
    Biff8FunctionEntry::fixed(305, "SUMX2PY2", 2),
    Biff8FunctionEntry::fixed(306, "CHITEST", 2),
    Biff8FunctionEntry::fixed(307, "CORREL", 2),
    Biff8FunctionEntry::fixed(308, "COVAR", 2),
    Biff8FunctionEntry::fixed(309, "FORECAST", 3),
    Biff8FunctionEntry::fixed(310, "FTEST", 2),
    Biff8FunctionEntry::fixed(311, "INTERCEPT", 2),
    Biff8FunctionEntry::fixed(312, "PEARSON", 2),
    Biff8FunctionEntry::fixed(313, "RSQ", 2),
    Biff8FunctionEntry::fixed(314, "STEYX", 2),
    Biff8FunctionEntry::fixed(315, "SLOPE", 2),
    Biff8FunctionEntry::fixed(316, "TTEST", 4),
    Biff8FunctionEntry::var(317, "PROB", 3, 4),
    Biff8FunctionEntry::var(318, "DEVSQ", 1, 30),
    Biff8FunctionEntry::var(319, "GEOMEAN", 1, 30),
    Biff8FunctionEntry::var(320, "HARMEAN", 1, 30),
    Biff8FunctionEntry::var(321, "SUMSQ", 1, 30),
    Biff8FunctionEntry::var(322, "KURT", 1, 30),
    Biff8FunctionEntry::var(323, "SKEW", 1, 30),
    Biff8FunctionEntry::var(324, "ZTEST", 2, 3),
    Biff8FunctionEntry::fixed(325, "LARGE", 2),
    Biff8FunctionEntry::fixed(326, "SMALL", 2),
    Biff8FunctionEntry::fixed(327, "QUARTILE", 2),
    Biff8FunctionEntry::fixed(328, "PERCENTILE", 2),
    Biff8FunctionEntry::var(329, "PERCENTRANK", 2, 3),
    Biff8FunctionEntry::var(330, "MODE", 1, 30),
    Biff8FunctionEntry::fixed(331, "TRIMMEAN", 2),
    Biff8FunctionEntry::fixed(332, "TINV", 2),
    Biff8FunctionEntry::var(336, "CONCATENATE", 1, 30),
    Biff8FunctionEntry::fixed(337, "POWER", 2),
    Biff8FunctionEntry::fixed(342, "RADIANS", 1),
    Biff8FunctionEntry::fixed(343, "DEGREES", 1),
    Biff8FunctionEntry::var(344, "SUBTOTAL", 2, 30),
    Biff8FunctionEntry::var(345, "SUMIF", 2, 3),
    Biff8FunctionEntry::fixed(346, "COUNTIF", 2),
    Biff8FunctionEntry::fixed(347, "COUNTBLANK", 1),
    Biff8FunctionEntry::fixed(350, "ISPMT", 4),
    Biff8FunctionEntry::fixed(351, "DATEDIF", 3),
    Biff8FunctionEntry::fixed(352, "DATESTRING", 1),
    Biff8FunctionEntry::fixed(353, "NUMBERSTRING", 2),
    Biff8FunctionEntry::var(354, "ROMAN", 1, 2),
    Biff8FunctionEntry::var(358, "GETPIVOTDATA", 2, 30),
    Biff8FunctionEntry::var(359, "HYPERLINK", 1, 2),
    Biff8FunctionEntry::fixed(360, "PHONETIC", 1),
    Biff8FunctionEntry::var(361, "AVERAGEA", 1, 30),
    Biff8FunctionEntry::var(362, "MAXA", 1, 30),
    Biff8FunctionEntry::var(363, "MINA", 1, 30),
    Biff8FunctionEntry::var(364, "STDEVPA", 1, 30),
    Biff8FunctionEntry::var(365, "VARPA", 1, 30),
    Biff8FunctionEntry::var(366, "STDEVA", 1, 30),
    Biff8FunctionEntry::var(367, "VARA", 1, 30),
];

/// Look up a BIFF8 built-in function entry by its numeric `Ftab` index (O(log N) binary search).
pub fn lookup_biff8_function_by_index(index: u16) -> Option<&'static Biff8FunctionEntry> {
    BIFF8_BUILTIN_FUNCTIONS
        .binary_search_by_key(&index, |e| e.index)
        .ok()
        .map(|pos| &BIFF8_BUILTIN_FUNCTIONS[pos])
}

/// Look up a BIFF8 built-in function entry by canonical uppercase name.
pub fn lookup_biff8_function_by_name(name: &str) -> Option<&'static Biff8FunctionEntry> {
    let upper = name.to_ascii_uppercase();
    BIFF8_BUILTIN_FUNCTIONS
        .iter()
        .find(|e| e.name == upper.as_str())
}

/// Convert a BIFF8 error byte (`BErr`) to `CalcError` / canonical literal.
pub fn biff8_error_byte_to_literal(code: u8) -> &'static str {
    match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        0x2B => "#GETTING_DATA",
        _ => "#VALUE!",
    }
}

/// Convert `CalcError` into its BIFF8 `BErr` byte.
pub fn calc_error_to_biff8_byte(err: CalcError) -> u8 {
    match err {
        CalcError::Null => 0x00,
        CalcError::DivZero => 0x07,
        CalcError::Value => 0x0F,
        CalcError::Ref => 0x17,
        CalcError::Name => 0x1D,
        CalcError::Num => 0x24,
        _ => 0x2A,
    }
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    let sl = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

fn read_f64(buf: &[u8], off: usize) -> Option<f64> {
    let sl = buf.get(off..off + 8)?;
    Some(f64::from_le_bytes([
        sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7],
    ]))
}

/// Decode a BIFF8 `ShortXLUnicodeString` (1-byte cch + 1-byte flags + chars)
/// used inside `PtgStr` (0x17). Returns `(decoded_string, total_bytes_consumed)`.
pub fn decode_biff8_short_string(buf: &[u8], off: usize) -> Option<(String, usize)> {
    let cch = *buf.get(off)? as usize;
    let flags = *buf.get(off + 1)?;
    let is_utf16 = (flags & 0x01) != 0;
    let payload_start = off + 2;
    if is_utf16 {
        let byte_len = cch.checked_mul(2)?;
        let slice = buf.get(payload_start..payload_start + byte_len)?;
        let mut units = Vec::with_capacity(cch);
        for i in 0..cch {
            units.push(u16::from_le_bytes([slice[i * 2], slice[i * 2 + 1]]));
        }
        Some((String::from_utf16_lossy(&units), 2 + byte_len))
    } else {
        let slice = buf.get(payload_start..payload_start + cch)?;
        let s: String = slice.iter().map(|&b| b as char).collect();
        Some((s, 2 + cch))
    }
}

/// Encode a `ShortXLUnicodeString` for `PtgStr` (max 255 UTF-16 code units).
pub fn encode_biff8_short_string(text: &str, out: &mut Vec<u8>) {
    let is_latin1 = text.chars().all(|c| (c as u32) <= 0xFF);
    if is_latin1 {
        let chars: Vec<u8> = text.chars().take(255).map(|c| c as u8).collect();
        out.push(chars.len() as u8);
        out.push(0x00);
        out.extend_from_slice(&chars);
    } else {
        let units: Vec<u16> = text.encode_utf16().take(255).collect();
        out.push(units.len() as u8);
        out.push(0x01);
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
}

/// Parse a raw BIFF8 `Rgce` byte stream into a structured sequence of `Biff8Ptg` tokens.
pub fn parse_biff8_ptg_stream(rgce: &[u8]) -> Result<Vec<Biff8Ptg>, Biff8FormulaError> {
    if rgce.is_empty() {
        return Err(Biff8FormulaError::EmptyTokenStream);
    }
    if rgce.len() > MAX_BIFF8_RGCE_BYTES {
        return Err(Biff8FormulaError::SizeLimitExceeded(rgce.len()));
    }
    let mut tokens = Vec::new();
    let mut pos = 0usize;
    while pos < rgce.len() {
        let ptg = rgce[pos];
        let start = pos;
        pos += 1;
        match ptg {
            0x01 => {
                let row = read_u16(rgce, pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                let col = read_u16(rgce, pos + 2)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 4;
                tokens.push(Biff8Ptg::Exp { row, col });
            }
            0x02 => {
                let row = read_u16(rgce, pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                let col = read_u16(rgce, pos + 2)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 4;
                tokens.push(Biff8Ptg::Tbl { row, col });
            }
            0x03 => tokens.push(Biff8Ptg::Add),
            0x04 => tokens.push(Biff8Ptg::Sub),
            0x05 => tokens.push(Biff8Ptg::Mul),
            0x06 => tokens.push(Biff8Ptg::Div),
            0x07 => tokens.push(Biff8Ptg::Power),
            0x08 => tokens.push(Biff8Ptg::Concat),
            0x09 => tokens.push(Biff8Ptg::Lt),
            0x0A => tokens.push(Biff8Ptg::Le),
            0x0B => tokens.push(Biff8Ptg::Eq),
            0x0C => tokens.push(Biff8Ptg::Ge),
            0x0D => tokens.push(Biff8Ptg::Gt),
            0x0E => tokens.push(Biff8Ptg::Ne),
            0x0F => tokens.push(Biff8Ptg::Isect),
            0x10 => tokens.push(Biff8Ptg::List),
            0x11 => tokens.push(Biff8Ptg::Range),
            0x12 => tokens.push(Biff8Ptg::UPlus),
            0x13 => tokens.push(Biff8Ptg::UMinus),
            0x14 => tokens.push(Biff8Ptg::Percent),
            0x15 => tokens.push(Biff8Ptg::Paren),
            0x16 => tokens.push(Biff8Ptg::MissArg),
            0x17 => {
                let (s, used) = decode_biff8_short_string(rgce, pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += used;
                tokens.push(Biff8Ptg::Str(s));
            }
            0x19 => {
                let flags = *rgce
                    .get(pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                let data = read_u16(rgce, pos + 1)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 3;
                if (flags & 0x10) != 0 {
                    tokens.push(Biff8Ptg::AttrSum);
                } else if (flags & 0x01) != 0 {
                    tokens.push(Biff8Ptg::AttrVolatile);
                } else if (flags & 0x04) != 0 {
                    // PtgAttrChoose has (data + 1) u16 jump offsets following
                    let jump_bytes = (data as usize + 1).saturating_mul(2);
                    if pos + jump_bytes > rgce.len() {
                        return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                    }
                    pos += jump_bytes;
                    tokens.push(Biff8Ptg::AttrSkip { flags, data });
                } else if (flags & 0x40) != 0 {
                    tokens.push(Biff8Ptg::AttrSpace {
                        space_type: (data & 0xFF) as u8,
                        count: (data >> 8) as u8,
                    });
                } else {
                    tokens.push(Biff8Ptg::AttrSkip { flags, data });
                }
            }
            0x1C => {
                let code = *rgce
                    .get(pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 1;
                tokens.push(Biff8Ptg::Err(code));
            }
            0x1D => {
                let b = *rgce
                    .get(pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 1;
                tokens.push(Biff8Ptg::Bool(b != 0));
            }
            0x1E => {
                let v = read_u16(rgce, pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 2;
                tokens.push(Biff8Ptg::Int(v));
            }
            0x1F => {
                let v = read_f64(rgce, pos)
                    .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                pos += 8;
                tokens.push(Biff8Ptg::Num(v));
            }
            _ => {
                let cls = PtgClass::from_ptg(ptg);
                match PtgClass::base_code(ptg) {
                    0x20 => {
                        if pos + 7 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        let cols = rgce[pos];
                        let rows = read_u16(rgce, pos + 1).unwrap_or(0);
                        pos += 7;
                        tokens.push(Biff8Ptg::Array { cls, cols, rows });
                    }
                    0x21 => {
                        let func_idx = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 2;
                        tokens.push(Biff8Ptg::Func { cls, func_idx });
                    }
                    0x22 => {
                        let argc = *rgce
                            .get(pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?
                            & 0x7F;
                        let func_idx = read_u16(rgce, pos + 1)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?
                            & 0x7FFF;
                        pos += 3;
                        tokens.push(Biff8Ptg::FuncVar {
                            cls,
                            argc,
                            func_idx,
                        });
                    }
                    0x23 => {
                        let name_idx = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        if pos + 4 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        pos += 4;
                        tokens.push(Biff8Ptg::Name { cls, name_idx });
                    }
                    0x24 => {
                        let r = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 4;
                        tokens.push(Biff8Ptg::Ref {
                            cls,
                            cell: Biff8CellRef::decode(r, c),
                        });
                    }
                    0x25 => {
                        let r1 = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let r2 = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c1 = read_u16(rgce, pos + 4)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c2 = read_u16(rgce, pos + 6)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 8;
                        tokens.push(Biff8Ptg::Area {
                            cls,
                            area: Biff8AreaRef::decode(r1, r2, c1, c2),
                        });
                    }
                    0x26 => {
                        if pos + 6 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        let cce = read_u16(rgce, pos + 4).unwrap_or(0);
                        pos += 6;
                        tokens.push(Biff8Ptg::MemArea { cls, cce });
                    }
                    0x27 => {
                        if pos + 6 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        let cce = read_u16(rgce, pos + 4).unwrap_or(0);
                        pos += 6;
                        tokens.push(Biff8Ptg::MemErr { cls, cce });
                    }
                    0x28 => {
                        if pos + 6 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        let cce = read_u16(rgce, pos + 4).unwrap_or(0);
                        pos += 6;
                        tokens.push(Biff8Ptg::MemNoMem { cls, cce });
                    }
                    0x29 => {
                        let cce = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 2;
                        tokens.push(Biff8Ptg::MemFunc { cls, cce });
                    }
                    0x2A => {
                        if pos + 4 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        pos += 4;
                        tokens.push(Biff8Ptg::RefErr { cls });
                    }
                    0x2B => {
                        if pos + 8 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        pos += 8;
                        tokens.push(Biff8Ptg::AreaErr { cls });
                    }
                    0x2C => {
                        let r = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 4;
                        tokens.push(Biff8Ptg::RefN {
                            cls,
                            cell: Biff8CellRef::decode(r, c),
                        });
                    }
                    0x2D => {
                        let r1 = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let r2 = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c1 = read_u16(rgce, pos + 4)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c2 = read_u16(rgce, pos + 6)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 8;
                        tokens.push(Biff8Ptg::AreaN {
                            cls,
                            area: Biff8AreaRef::decode(r1, r2, c1, c2),
                        });
                    }
                    0x39 => {
                        let ixti = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let name_idx = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        if pos + 6 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        pos += 6;
                        tokens.push(Biff8Ptg::NameX {
                            cls,
                            ixti,
                            name_idx,
                        });
                    }
                    0x3A => {
                        let ixti = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let r = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c = read_u16(rgce, pos + 4)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 6;
                        tokens.push(Biff8Ptg::Ref3d {
                            cls,
                            ixti,
                            cell: Biff8CellRef::decode(r, c),
                        });
                    }
                    0x3B => {
                        let ixti = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let r1 = read_u16(rgce, pos + 2)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let r2 = read_u16(rgce, pos + 4)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c1 = read_u16(rgce, pos + 6)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        let c2 = read_u16(rgce, pos + 8)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        pos += 10;
                        tokens.push(Biff8Ptg::Area3d {
                            cls,
                            ixti,
                            area: Biff8AreaRef::decode(r1, r2, c1, c2),
                        });
                    }
                    0x3C => {
                        let ixti = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        if pos + 6 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        pos += 6;
                        tokens.push(Biff8Ptg::RefErr3d { cls, ixti });
                    }
                    0x3D => {
                        let ixti = read_u16(rgce, pos)
                            .ok_or(Biff8FormulaError::TruncatedToken { offset: start, ptg })?;
                        if pos + 10 > rgce.len() {
                            return Err(Biff8FormulaError::TruncatedToken { offset: start, ptg });
                        }
                        pos += 10;
                        tokens.push(Biff8Ptg::AreaErr3d { cls, ixti });
                    }
                    _ => return Err(Biff8FormulaError::UnsupportedToken { offset: start, ptg }),
                }
            }
        }
    }
    Ok(tokens)
}

fn format_biff_number(v: f64) -> String {
    if v.is_nan() || v.is_infinite() {
        return "#NUM!".to_owned();
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn escape_formula_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

/// Decompile a BIFF8 `Rgce` RPN stream into an Excel A1 formula string (`=SUM(A1:A10)`).
pub fn decompile_biff8_rpn(
    rgce: &[u8],
    base_row_0: u32,
    base_col_0: u16,
    ctx: &Biff8FormulaContext,
) -> Result<String, Biff8FormulaError> {
    let tokens = parse_biff8_ptg_stream(rgce)?;
    decompile_biff8_tokens(&tokens, base_row_0, base_col_0, ctx)
}

/// Decompile structured `Biff8Ptg` tokens into an Excel A1 formula string.
pub fn decompile_biff8_tokens(
    tokens: &[Biff8Ptg],
    base_row_0: u32,
    base_col_0: u16,
    ctx: &Biff8FormulaContext,
) -> Result<String, Biff8FormulaError> {
    let mut stack: Vec<String> = Vec::with_capacity(32);

    let push_checked =
        |st: &mut Vec<String>, val: String, idx: usize| -> Result<(), Biff8FormulaError> {
            if st.len() >= MAX_BIFF8_STACK_DEPTH {
                return Err(Biff8FormulaError::StackOverflow { offset: idx });
            }
            st.push(val);
            Ok(())
        };

    for (idx, tok) in tokens.iter().enumerate() {
        match tok {
            Biff8Ptg::AttrVolatile
            | Biff8Ptg::AttrSkip { .. }
            | Biff8Ptg::AttrSpace { .. }
            | Biff8Ptg::MemArea { .. }
            | Biff8Ptg::MemErr { .. }
            | Biff8Ptg::MemNoMem { .. }
            | Biff8Ptg::MemFunc { .. } => {}
            Biff8Ptg::Exp { row, col } => {
                return Err(Biff8FormulaError::FormulaParseError(format!(
                    "shared/array formula pointer to ({row},{col}) must be resolved via SHRFMLA"
                )));
            }
            Biff8Ptg::Tbl { row, col } => {
                push_checked(&mut stack, format!("TABLE({row},{col})"), idx)?;
            }
            Biff8Ptg::Add
            | Biff8Ptg::Sub
            | Biff8Ptg::Mul
            | Biff8Ptg::Div
            | Biff8Ptg::Power
            | Biff8Ptg::Concat
            | Biff8Ptg::Lt
            | Biff8Ptg::Le
            | Biff8Ptg::Eq
            | Biff8Ptg::Ge
            | Biff8Ptg::Gt
            | Biff8Ptg::Ne
            | Biff8Ptg::Isect
            | Biff8Ptg::List
            | Biff8Ptg::Range => {
                let rhs = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x03,
                })?;
                let lhs = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x03,
                })?;
                let op = match tok {
                    Biff8Ptg::Add => "+",
                    Biff8Ptg::Sub => "-",
                    Biff8Ptg::Mul => "*",
                    Biff8Ptg::Div => "/",
                    Biff8Ptg::Power => "^",
                    Biff8Ptg::Concat => "&",
                    Biff8Ptg::Lt => "<",
                    Biff8Ptg::Le => "<=",
                    Biff8Ptg::Eq => "=",
                    Biff8Ptg::Ge => ">=",
                    Biff8Ptg::Gt => ">",
                    Biff8Ptg::Ne => "<>",
                    Biff8Ptg::Isect => " ",
                    Biff8Ptg::List => ",",
                    Biff8Ptg::Range => ":",
                    _ => "+",
                };
                push_checked(&mut stack, format!("{lhs}{op}{rhs}"), idx)?;
            }
            Biff8Ptg::UPlus => {
                let a = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x12,
                })?;
                push_checked(&mut stack, format!("+{a}"), idx)?;
            }
            Biff8Ptg::UMinus => {
                let a = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x13,
                })?;
                push_checked(&mut stack, format!("-{a}"), idx)?;
            }
            Biff8Ptg::Percent => {
                let a = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x14,
                })?;
                push_checked(&mut stack, format!("{a}%"), idx)?;
            }
            Biff8Ptg::Paren => {
                let a = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x15,
                })?;
                push_checked(&mut stack, format!("({a})"), idx)?;
            }
            Biff8Ptg::MissArg => {
                push_checked(&mut stack, String::new(), idx)?;
            }
            Biff8Ptg::Str(s) => {
                push_checked(&mut stack, escape_formula_string(s), idx)?;
            }
            Biff8Ptg::AttrSum => {
                let a = stack.pop().ok_or(Biff8FormulaError::StackUnderflow {
                    offset: idx,
                    ptg: 0x19,
                })?;
                push_checked(&mut stack, format!("SUM({a})"), idx)?;
            }
            Biff8Ptg::Err(code) => {
                push_checked(
                    &mut stack,
                    biff8_error_byte_to_literal(*code).to_owned(),
                    idx,
                )?;
            }
            Biff8Ptg::Bool(b) => {
                push_checked(
                    &mut stack,
                    if *b { "TRUE" } else { "FALSE" }.to_owned(),
                    idx,
                )?;
            }
            Biff8Ptg::Int(v) => {
                push_checked(&mut stack, v.to_string(), idx)?;
            }
            Biff8Ptg::Num(v) => {
                push_checked(&mut stack, format_biff_number(*v), idx)?;
            }
            Biff8Ptg::Array { .. } => {
                push_checked(&mut stack, "{0}".to_owned(), idx)?;
            }
            Biff8Ptg::Func { func_idx, .. } => {
                let entry = lookup_biff8_function_by_index(*func_idx)
                    .ok_or(Biff8FormulaError::UnknownFunctionIndex(*func_idx))?;
                let argc = entry.min_args as usize;
                if stack.len() < argc {
                    return Err(Biff8FormulaError::StackUnderflow {
                        offset: idx,
                        ptg: 0x21,
                    });
                }
                let start = stack.len() - argc;
                let args: Vec<String> = stack.drain(start..).collect();
                let mut call = String::new();
                let _ = write!(&mut call, "{}({})", entry.name, args.join(","));
                push_checked(&mut stack, call, idx)?;
            }
            Biff8Ptg::FuncVar { argc, func_idx, .. } => {
                let n = *argc as usize;
                if stack.len() < n {
                    return Err(Biff8FormulaError::StackUnderflow {
                        offset: idx,
                        ptg: 0x22,
                    });
                }
                let start = stack.len() - n;
                let args: Vec<String> = stack.drain(start..).collect();
                if *func_idx == 255 {
                    // User-defined / Analysis ToolPak / XLFN function: first arg is the name
                    let mut it = args.into_iter();
                    let fn_name = it.next().unwrap_or_else(|| "UNKNOWN".to_owned());
                    let rest: Vec<String> = it.collect();
                    push_checked(&mut stack, format!("{fn_name}({})", rest.join(",")), idx)?;
                } else {
                    let entry = lookup_biff8_function_by_index(*func_idx)
                        .ok_or(Biff8FormulaError::UnknownFunctionIndex(*func_idx))?;
                    push_checked(
                        &mut stack,
                        format!("{}({})", entry.name, args.join(",")),
                        idx,
                    )?;
                }
            }
            Biff8Ptg::Name { name_idx, .. } => {
                let resolved = name_idx
                    .checked_sub(1)
                    .and_then(|i| ctx.defined_names.get(i as usize))
                    .cloned()
                    .unwrap_or_else(|| format!("NAME_{name_idx}"));
                push_checked(&mut stack, resolved, idx)?;
            }
            Biff8Ptg::NameX { name_idx, .. } => {
                let resolved = name_idx
                    .checked_sub(1)
                    .and_then(|i| ctx.defined_names.get(i as usize))
                    .cloned()
                    .unwrap_or_else(|| format!("EXTNAME_{name_idx}"));
                push_checked(&mut stack, resolved, idx)?;
            }
            Biff8Ptg::Ref { cell, .. } => {
                push_checked(
                    &mut stack,
                    cell.format_a1(base_row_0, base_col_0, false),
                    idx,
                )?;
            }
            Biff8Ptg::RefN { cell, .. } => {
                push_checked(
                    &mut stack,
                    cell.format_a1(base_row_0, base_col_0, true),
                    idx,
                )?;
            }
            Biff8Ptg::Area { area, .. } => {
                push_checked(
                    &mut stack,
                    area.format_a1(base_row_0, base_col_0, false),
                    idx,
                )?;
            }
            Biff8Ptg::AreaN { area, .. } => {
                push_checked(
                    &mut stack,
                    area.format_a1(base_row_0, base_col_0, true),
                    idx,
                )?;
            }
            Biff8Ptg::RefErr { .. } | Biff8Ptg::AreaErr { .. } => {
                push_checked(&mut stack, "#REF!".to_owned(), idx)?;
            }
            Biff8Ptg::Ref3d { ixti, cell, .. } => {
                let prefix = ctx
                    .resolve_ixti_prefix(*ixti)
                    .ok_or(Biff8FormulaError::InvalidExternSheetIndex(*ixti))?;
                let a1 = cell.format_a1(base_row_0, base_col_0, false);
                push_checked(&mut stack, format!("{prefix}!{a1}"), idx)?;
            }
            Biff8Ptg::Area3d { ixti, area, .. } => {
                let prefix = ctx
                    .resolve_ixti_prefix(*ixti)
                    .ok_or(Biff8FormulaError::InvalidExternSheetIndex(*ixti))?;
                let a1 = area.format_a1(base_row_0, base_col_0, false);
                push_checked(&mut stack, format!("{prefix}!{a1}"), idx)?;
            }
            Biff8Ptg::RefErr3d { ixti, .. } | Biff8Ptg::AreaErr3d { ixti, .. } => {
                let s = match ctx.resolve_ixti_prefix(*ixti) {
                    Some(prefix) => format!("{prefix}!#REF!"),
                    None => "#REF!".to_owned(),
                };
                push_checked(&mut stack, s, idx)?;
            }
        }
    }

    if stack.len() != 1 {
        return Err(Biff8FormulaError::TrailingStackItems(stack.len()));
    }
    let mut body = stack.pop().unwrap_or_default();
    body.insert(0, '=');
    Ok(body)
}

/// Compile an Excel A1 formula string (`=SUM(A1:A10)*2`) into a BIFF8 `Rgce` RPN byte vector.
pub fn compile_formula_to_biff8_rpn(
    formula: &str,
    ctx: &mut Biff8FormulaContext,
) -> Result<Vec<u8>, Biff8FormulaError> {
    let expr = parse_formula(formula)
        .map_err(|e| Biff8FormulaError::FormulaParseError(format!("{e:?}")))?;
    let mut out = Vec::with_capacity(64);
    emit_expr_rpn(&expr, PtgClass::Value, ctx, &mut out)?;
    if out.len() > MAX_BIFF8_RGCE_BYTES {
        return Err(Biff8FormulaError::SizeLimitExceeded(out.len()));
    }
    Ok(out)
}

fn anchor_to_biff8_cell(a: AnchorAddr) -> Result<Biff8CellRef, Biff8FormulaError> {
    if a.addr.row == 0 || a.addr.row > 65_536 || a.addr.col == 0 || a.addr.col > 256 {
        return Err(Biff8FormulaError::OutOfBiff8Bounds {
            row: a.addr.row,
            col: a.addr.col,
        });
    }
    Ok(Biff8CellRef {
        row_raw: (a.addr.row - 1) as u16,
        col_raw: (a.addr.col - 1) as u8,
        col_relative: !a.lock_col,
        row_relative: !a.lock_row,
    })
}

fn emit_expr_rpn(
    expr: &Expr,
    desired_class: PtgClass,
    ctx: &mut Biff8FormulaContext,
    out: &mut Vec<u8>,
) -> Result<(), Biff8FormulaError> {
    match expr {
        Expr::Number(n) => {
            if n.is_finite()
                && *n >= 0.0
                && *n <= 65535.0
                && n.fract() == 0.0
                && *n == (*n as u16) as f64
            {
                out.push(0x1E);
                out.extend_from_slice(&(*n as u16).to_le_bytes());
            } else {
                out.push(0x1F);
                out.extend_from_slice(&n.to_le_bytes());
            }
        }
        Expr::Bool(b) => {
            out.push(0x1D);
            out.push(u8::from(*b));
        }
        Expr::Text(s) => {
            out.push(0x17);
            encode_biff8_short_string(s, out);
        }
        Expr::ErrorLit(e) => {
            out.push(0x1C);
            out.push(calc_error_to_biff8_byte(*e));
        }
        Expr::Omitted => {
            out.push(0x16);
        }
        Expr::Paren(inner) => {
            emit_expr_rpn(inner, desired_class, ctx, out)?;
            out.push(0x15);
        }
        Expr::UnaryPlus(inner) => {
            emit_expr_rpn(inner, PtgClass::Value, ctx, out)?;
            out.push(0x12);
        }
        Expr::UnaryNeg(inner) => {
            emit_expr_rpn(inner, PtgClass::Value, ctx, out)?;
            out.push(0x13);
        }
        Expr::Percent(inner) => {
            emit_expr_rpn(inner, PtgClass::Value, ctx, out)?;
            out.push(0x14);
        }
        Expr::Binary(op, lhs, rhs) => {
            emit_expr_rpn(lhs, PtgClass::Value, ctx, out)?;
            emit_expr_rpn(rhs, PtgClass::Value, ctx, out)?;
            let code = match op {
                BinOp::Add => 0x03,
                BinOp::Sub => 0x04,
                BinOp::Mul => 0x05,
                BinOp::Div => 0x06,
                BinOp::Pow => 0x07,
                BinOp::Concat => 0x08,
                BinOp::Lt => 0x09,
                BinOp::Le => 0x0A,
                BinOp::Eq => 0x0B,
                BinOp::Ge => 0x0C,
                BinOp::Gt => 0x0D,
                BinOp::Ne => 0x0E,
            };
            out.push(code);
        }
        Expr::RefIntersect(lhs, rhs) => {
            emit_expr_rpn(lhs, PtgClass::Reference, ctx, out)?;
            emit_expr_rpn(rhs, PtgClass::Reference, ctx, out)?;
            out.push(0x0F);
        }
        Expr::DynamicRange(lhs, rhs) => {
            emit_expr_rpn(lhs, PtgClass::Reference, ctx, out)?;
            emit_expr_rpn(rhs, PtgClass::Reference, ctx, out)?;
            out.push(0x11);
        }
        Expr::RefUnion(items) => {
            if items.is_empty() {
                return Err(Biff8FormulaError::EmptyTokenStream);
            }
            emit_expr_rpn(&items[0], PtgClass::Reference, ctx, out)?;
            for item in &items[1..] {
                emit_expr_rpn(item, PtgClass::Reference, ctx, out)?;
                out.push(0x10);
            }
        }
        Expr::ImplicitIntersect(inner) => {
            emit_expr_rpn(inner, PtgClass::Value, ctx, out)?;
        }
        Expr::Cell(qual, anchor) => {
            let cell = anchor_to_biff8_cell(*anchor)?;
            match qual {
                SheetQual::Local => {
                    out.push(PtgClass::encode_with_base(0x24, desired_class));
                    out.extend_from_slice(&cell.encode_bytes());
                }
                SheetQual::Named(sheet_name) => {
                    let ixti = ctx.find_or_add_sheet_ixti(sheet_name);
                    out.push(PtgClass::encode_with_base(0x3A, desired_class));
                    out.extend_from_slice(&ixti.to_le_bytes());
                    out.extend_from_slice(&cell.encode_bytes());
                }
            }
        }
        Expr::Range(qual, a1, a2) => {
            let area = Biff8AreaRef {
                first: anchor_to_biff8_cell(*a1)?,
                last: anchor_to_biff8_cell(*a2)?,
            };
            match qual {
                SheetQual::Local => {
                    out.push(PtgClass::encode_with_base(0x25, desired_class));
                    out.extend_from_slice(&area.encode_bytes());
                }
                SheetQual::Named(sheet_name) => {
                    let ixti = ctx.find_or_add_sheet_ixti(sheet_name);
                    out.push(PtgClass::encode_with_base(0x3B, desired_class));
                    out.extend_from_slice(&ixti.to_le_bytes());
                    out.extend_from_slice(&area.encode_bytes());
                }
            }
        }
        Expr::FullColRange(qual, c1, c2) => {
            if *c1 == 0 || *c1 > 256 || *c2 == 0 || *c2 > 256 {
                return Err(Biff8FormulaError::OutOfBiff8Bounds {
                    row: 1,
                    col: (*c1).max(*c2),
                });
            }
            let area = Biff8AreaRef {
                first: Biff8CellRef {
                    row_raw: 0,
                    col_raw: (*c1 - 1) as u8,
                    col_relative: true,
                    row_relative: false,
                },
                last: Biff8CellRef {
                    row_raw: 65_535,
                    col_raw: (*c2 - 1) as u8,
                    col_relative: true,
                    row_relative: false,
                },
            };
            match qual {
                SheetQual::Local => {
                    out.push(PtgClass::encode_with_base(0x25, desired_class));
                    out.extend_from_slice(&area.encode_bytes());
                }
                SheetQual::Named(sheet_name) => {
                    let ixti = ctx.find_or_add_sheet_ixti(sheet_name);
                    out.push(PtgClass::encode_with_base(0x3B, desired_class));
                    out.extend_from_slice(&ixti.to_le_bytes());
                    out.extend_from_slice(&area.encode_bytes());
                }
            }
        }
        Expr::FullRowRange(qual, r1, r2) => {
            if *r1 == 0 || *r1 > 65_536 || *r2 == 0 || *r2 > 65_536 {
                return Err(Biff8FormulaError::OutOfBiff8Bounds {
                    row: (*r1).max(*r2),
                    col: 1,
                });
            }
            let area = Biff8AreaRef {
                first: Biff8CellRef {
                    row_raw: (*r1 - 1) as u16,
                    col_raw: 0,
                    col_relative: false,
                    row_relative: true,
                },
                last: Biff8CellRef {
                    row_raw: (*r2 - 1) as u16,
                    col_raw: 255,
                    col_relative: false,
                    row_relative: true,
                },
            };
            match qual {
                SheetQual::Local => {
                    out.push(PtgClass::encode_with_base(0x25, desired_class));
                    out.extend_from_slice(&area.encode_bytes());
                }
                SheetQual::Named(sheet_name) => {
                    let ixti = ctx.find_or_add_sheet_ixti(sheet_name);
                    out.push(PtgClass::encode_with_base(0x3B, desired_class));
                    out.extend_from_slice(&ixti.to_le_bytes());
                    out.extend_from_slice(&area.encode_bytes());
                }
            }
        }
        Expr::NamedRef(name) => {
            let idx = if let Some(pos) = ctx
                .defined_names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(name))
            {
                (pos + 1) as u16
            } else {
                ctx.defined_names.push(name.clone());
                ctx.defined_names.len() as u16
            };
            out.push(PtgClass::encode_with_base(0x23, desired_class));
            out.extend_from_slice(&idx.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
        }
        Expr::Call(fn_name, args) => {
            let upper = fn_name.to_ascii_uppercase();
            if upper == "SUM" && args.len() == 1 {
                emit_expr_rpn(&args[0], PtgClass::Reference, ctx, out)?;
                out.push(0x19);
                out.push(0x10);
                out.extend_from_slice(&0u16.to_le_bytes());
                return Ok(());
            }
            let entry = lookup_biff8_function_by_name(&upper)
                .ok_or_else(|| Biff8FormulaError::UnknownFunctionName(upper.clone()))?;
            let arg_cls = if matches!(
                entry.name,
                "SUM"
                    | "AVERAGE"
                    | "MIN"
                    | "MAX"
                    | "COUNT"
                    | "COUNTA"
                    | "INDEX"
                    | "OFFSET"
                    | "VLOOKUP"
                    | "HLOOKUP"
                    | "MATCH"
                    | "SUMIF"
                    | "COUNTIF"
                    | "ROW"
                    | "COLUMN"
                    | "ROWS"
                    | "COLUMNS"
                    | "AREAS"
            ) {
                PtgClass::Reference
            } else {
                PtgClass::Value
            };
            for arg in args {
                emit_expr_rpn(arg, arg_cls, ctx, out)?;
            }
            if entry.min_args == entry.max_args && args.len() == entry.min_args as usize {
                out.push(PtgClass::encode_with_base(0x21, desired_class));
                out.extend_from_slice(&entry.index.to_le_bytes());
            } else {
                out.push(PtgClass::encode_with_base(0x22, desired_class));
                out.push((args.len() as u8) & 0x7F);
                out.extend_from_slice(&entry.index.to_le_bytes());
            }
        }
        Expr::SpillRef(qual, anchor) => {
            emit_expr_rpn(&Expr::Cell(qual.clone(), *anchor), desired_class, ctx, out)?;
        }
        Expr::TableRef { .. } | Expr::ArrayLit(_) | Expr::Invoke(_, _) => {
            return Err(Biff8FormulaError::FormulaParseError(
                "structured references, lambdas, and inline array constants are not representable in BIFF8"
                    .to_owned(),
            ));
        }
    }
    Ok(())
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
