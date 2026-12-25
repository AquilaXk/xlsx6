use std::fmt;

pub const EXCEL_MAX_ROWS: u32 = 1_048_576;
pub const EXCEL_MAX_COLS: u16 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SheetId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct StringId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct StyleId(pub u16);

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GridError {
    RowOutOfBounds(u32),
    ColOutOfBounds(u16),
    SheetOutOfBounds(u16),
    InvalidA1Syntax(String),
    InvalidRangeSyntax(String),
    SnapshotDecode(String),
    SavepointNotFound(String),
}

impl fmt::Display for GridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GridError::RowOutOfBounds(r) => {
                write!(
                    f,
                    "row {} is outside spreadsheet bounds 1..={}",
                    r, EXCEL_MAX_ROWS
                )
            }
            GridError::ColOutOfBounds(c) => {
                write!(
                    f,
                    "column {} is outside spreadsheet bounds 1..={}",
                    c, EXCEL_MAX_COLS
                )
            }
            GridError::SheetOutOfBounds(s) => write!(f, "sheet id {} exceeds 14-bit limit", s),
            GridError::InvalidA1Syntax(s) => write!(f, "invalid A1 coordinate '{}'", s),
            GridError::InvalidRangeSyntax(s) => write!(f, "invalid A1 range '{}'", s),
            GridError::SnapshotDecode(msg) => write!(f, "columnar snapshot decode error: {}", msg),
            GridError::SavepointNotFound(name) => write!(f, "unknown savepoint '{}'", name),
        }
    }
}

impl std::error::Error for GridError {}

/// Single-register 64-bit bit-packed coordinate preserving sheet-major, row-major, column-major
/// lexicographical order under native integer comparison (`cmp rax, rbx`).
/// Bit layout: `[63..50: sheet (14b)] [49..30: row0 (20b)] [29..16: col0 (14b)] [1: lock_row] [0: lock_col]`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct PackedCoord(pub u64);

impl PackedCoord {
    const SHEET_SHIFT: u32 = 50;
    const ROW_SHIFT: u32 = 30;
    const COL_SHIFT: u32 = 16;
    const MASK_14: u64 = 0x3FFF;
    const MASK_20: u64 = 0xFFFFF;
    const FLAG_LOCK_COL: u64 = 0b01;
    const FLAG_LOCK_ROW: u64 = 0b10;

    #[inline]
    pub fn pack(
        sheet: SheetId,
        row: u32,
        col: u16,
        lock_row: bool,
        lock_col: bool,
    ) -> Result<Self, GridError> {
        if sheet.0 > Self::MASK_14 as u16 {
            return Err(GridError::SheetOutOfBounds(sheet.0));
        }
        if row == 0 || row > EXCEL_MAX_ROWS {
            return Err(GridError::RowOutOfBounds(row));
        }
        if col == 0 || col > EXCEL_MAX_COLS {
            return Err(GridError::ColOutOfBounds(col));
        }
        let r0 = (row - 1) as u64;
        let c0 = (col - 1) as u64;
        let flags = (if lock_row { Self::FLAG_LOCK_ROW } else { 0 })
            | (if lock_col { Self::FLAG_LOCK_COL } else { 0 });
        Ok(Self(
            ((sheet.0 as u64) << Self::SHEET_SHIFT)
                | (r0 << Self::ROW_SHIFT)
                | (c0 << Self::COL_SHIFT)
                | flags,
        ))
    }

    #[inline]
    pub const fn without_anchors(self) -> Self {
        Self(self.0 & !0xFFFF)
    }

    #[inline]
    pub const fn sheet(self) -> SheetId {
        SheetId(((self.0 >> Self::SHEET_SHIFT) & Self::MASK_14) as u16)
    }

    #[inline]
    pub const fn row(self) -> u32 {
        (((self.0 >> Self::ROW_SHIFT) & Self::MASK_20) as u32) + 1
    }

    #[inline]
    pub const fn col(self) -> u16 {
        (((self.0 >> Self::COL_SHIFT) & Self::MASK_14) as u16) + 1
    }

    #[inline]
    pub const fn lock_col(self) -> bool {
        (self.0 & Self::FLAG_LOCK_COL) != 0
    }

    #[inline]
    pub const fn lock_row(self) -> bool {
        (self.0 & Self::FLAG_LOCK_ROW) != 0
    }

    #[inline]
    pub const fn addr(self) -> CellAddr {
        CellAddr {
            row: self.row(),
            col: self.col(),
        }
    }
}

impl fmt::Debug for PackedCoord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "PackedCoord(s={}, {}{})",
            self.sheet().0,
            col_to_letters(self.col()),
            self.row()
        )
    }
}

/// 1-based spreadsheet cell coordinate bounded to `1..=1_048_576` rows and `1..=16_384` columns (`A..=XFD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellAddr {
    pub row: u32,
    pub col: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnchorAddr {
    pub addr: CellAddr,
    pub lock_col: bool,
    pub lock_row: bool,
}

impl CellAddr {
    #[inline]
    pub fn new(row: u32, col: u16) -> Result<Self, GridError> {
        if row == 0 || row > EXCEL_MAX_ROWS {
            return Err(GridError::RowOutOfBounds(row));
        }
        if col == 0 || col > EXCEL_MAX_COLS {
            return Err(GridError::ColOutOfBounds(col));
        }
        Ok(Self { row, col })
    }

    #[inline]
    pub fn pack(self, sheet: SheetId) -> PackedCoord {
        PackedCoord(
            ((sheet.0 as u64) << 50)
                | (((self.row - 1) as u64) << 30)
                | (((self.col - 1) as u64) << 16),
        )
    }

    pub fn from_a1(text: &str) -> Result<Self, GridError> {
        Ok(AnchorAddr::from_a1(text)?.addr)
    }

    pub fn from_a1_lenient(text: &str) -> Result<Self, GridError> {
        Ok(AnchorAddr::from_a1_inner(text, true)?.addr)
    }

    pub fn to_a1(self) -> String {
        format!("{}{}", col_to_letters(self.col), self.row)
    }
}

impl AnchorAddr {
    pub fn from_a1(text: &str) -> Result<Self, GridError> {
        Self::from_a1_inner(text, false)
    }

    fn from_a1_inner(text: &str, allow_leading_zero_row: bool) -> Result<Self, GridError> {
        let trimmed = text.trim();
        let bytes = trimmed.as_bytes();
        if bytes.is_empty() {
            return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
        }
        let mut idx = 0;
        let lock_col = if bytes.get(idx) == Some(&b'$') {
            idx += 1;
            true
        } else {
            false
        };

        let col_start = idx;
        let mut col_acc: u32 = 0;
        while idx < bytes.len() && bytes[idx].is_ascii_alphabetic() {
            let upper = bytes[idx].to_ascii_uppercase();
            col_acc = col_acc
                .checked_mul(26)
                .and_then(|v| v.checked_add((upper - b'A' + 1) as u32))
                .ok_or_else(|| GridError::InvalidA1Syntax(trimmed.to_owned()))?;
            idx += 1;
        }
        if idx == col_start || col_acc == 0 || col_acc > EXCEL_MAX_COLS as u32 {
            return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
        }

        let lock_row = if bytes.get(idx) == Some(&b'$') {
            idx += 1;
            true
        } else {
            false
        };

        if idx >= bytes.len() {
            return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
        }
        let row_slice = &bytes[idx..];
        if !allow_leading_zero_row && row_slice[0] == b'0' {
            return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
        }
        let mut row_acc: u32 = 0;
        for &b in row_slice {
            if !b.is_ascii_digit() {
                return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
            }
            row_acc = row_acc
                .checked_mul(10)
                .and_then(|v| v.checked_add((b - b'0') as u32))
                .ok_or_else(|| GridError::InvalidA1Syntax(trimmed.to_owned()))?;
        }
        let addr = CellAddr::new(row_acc, col_acc as u16)?;
        Ok(Self {
            addr,
            lock_col,
            lock_row,
        })
    }

    pub fn to_a1(self) -> String {
        let cp = if self.lock_col { "$" } else { "" };
        let rp = if self.lock_row { "$" } else { "" };
        format!(
            "{}{}{}{}",
            cp,
            col_to_letters(self.addr.col),
            rp,
            self.addr.row
        )
    }
}

/// Normalized 1-based inclusive cell rectangle `[min_row..=max_row, min_col..=max_col]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellRect {
    pub min_row: u32,
    pub min_col: u16,
    pub max_row: u32,
    pub max_col: u16,
}

impl CellRect {
    #[inline]
    pub fn single(a: CellAddr) -> Self {
        Self {
            min_row: a.row,
            min_col: a.col,
            max_row: a.row,
            max_col: a.col,
        }
    }

    #[inline]
    pub fn from_addrs(a: CellAddr, b: CellAddr) -> Self {
        Self {
            min_row: a.row.min(b.row),
            min_col: a.col.min(b.col),
            max_row: a.row.max(b.row),
            max_col: a.col.max(b.col),
        }
    }

    pub fn new(r1: u32, c1: u16, r2: u32, c2: u16) -> Result<Self, GridError> {
        let a = CellAddr::new(r1.min(r2), c1.min(c2))?;
        let b = CellAddr::new(r1.max(r2), c1.max(c2))?;
        Ok(Self {
            min_row: a.row,
            min_col: a.col,
            max_row: b.row,
            max_col: b.col,
        })
    }

    pub fn from_a1_range(spec: &str) -> Result<Self, GridError> {
        Self::from_a1_range_inner(spec, false)
    }

    pub fn from_a1_range_lenient(spec: &str) -> Result<Self, GridError> {
        Self::from_a1_range_inner(spec, true)
    }

    fn from_a1_range_inner(spec: &str, lenient: bool) -> Result<Self, GridError> {
        let parse_cell = |s: &str| {
            if lenient {
                CellAddr::from_a1_lenient(s)
            } else {
                CellAddr::from_a1(s)
            }
        };
        let trimmed = spec.trim();
        if let Some(colon) = trimmed.find(':') {
            let lhs = &trimmed[..colon];
            let rhs = &trimmed[colon + 1..];
            if let (Ok(a), Ok(b)) = (parse_cell(lhs), parse_cell(rhs)) {
                return Self::new(a.row, a.col, b.row, b.col);
            }
            let l_clean = lhs.trim().trim_start_matches('$');
            let r_clean = rhs.trim().trim_start_matches('$');
            if !l_clean.is_empty()
                && !r_clean.is_empty()
                && l_clean.bytes().all(|b| b.is_ascii_digit())
                && r_clean.bytes().all(|b| b.is_ascii_digit())
            {
                let r1 = l_clean
                    .parse::<u32>()
                    .map_err(|_| GridError::InvalidRangeSyntax(trimmed.to_owned()))?;
                let r2 = r_clean
                    .parse::<u32>()
                    .map_err(|_| GridError::InvalidRangeSyntax(trimmed.to_owned()))?;
                return Self::new(r1, 1, r2, EXCEL_MAX_COLS);
            }
            let c1 = letters_to_col(l_clean)?;
            let c2 = letters_to_col(r_clean)?;
            return Self::new(1, c1, EXCEL_MAX_ROWS, c2);
        }
        let single =
            parse_cell(trimmed).map_err(|_| GridError::InvalidRangeSyntax(trimmed.to_owned()))?;
        Ok(Self {
            min_row: single.row,
            min_col: single.col,
            max_row: single.row,
            max_col: single.col,
        })
    }

    pub fn to_a1_range(self) -> String {
        let tl = CellAddr {
            row: self.min_row,
            col: self.min_col,
        }
        .to_a1();
        if self.min_row == self.max_row && self.min_col == self.max_col {
            return tl;
        }
        let br = CellAddr {
            row: self.max_row,
            col: self.max_col,
        }
        .to_a1();
        format!("{}:{}", tl, br)
    }

    #[inline]
    pub const fn contains(self, addr: CellAddr) -> bool {
        addr.row >= self.min_row
            && addr.row <= self.max_row
            && addr.col >= self.min_col
            && addr.col <= self.max_col
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        self.min_row <= other.max_row
            && self.max_row >= other.min_row
            && self.min_col <= other.max_col
            && self.max_col >= other.min_col
    }

    #[inline]
    pub const fn cell_area(self) -> u64 {
        ((self.max_row - self.min_row + 1) as u64) * ((self.max_col - self.min_col + 1) as u64)
    }
}

pub fn col_to_letters(mut col: u16) -> String {
    let mut stack = [0u8; 3];
    let mut len = 0usize;
    while col > 0 {
        let rem = ((col - 1) % 26) as u8;
        stack[len] = b'A' + rem;
        len += 1;
        col = (col - 1) / 26;
    }
    let mut out = String::with_capacity(len);
    while len > 0 {
        len -= 1;
        out.push(stack[len] as char);
    }
    out
}

pub fn letters_to_col(letters: &str) -> Result<u16, GridError> {
    let trimmed = letters.trim();
    if trimmed.is_empty() {
        return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
    }
    let mut acc: u32 = 0;
    for b in trimmed.bytes() {
        if !b.is_ascii_alphabetic() {
            return Err(GridError::InvalidA1Syntax(trimmed.to_owned()));
        }
        acc = acc
            .checked_mul(26)
            .and_then(|v| v.checked_add((b.to_ascii_uppercase() - b'A' + 1) as u32))
            .ok_or_else(|| GridError::InvalidA1Syntax(trimmed.to_owned()))?;
    }
    if acc == 0 || acc > EXCEL_MAX_COLS as u32 {
        return Err(GridError::ColOutOfBounds(acc.min(u16::MAX as u32) as u16));
    }
    Ok(acc as u16)
}
