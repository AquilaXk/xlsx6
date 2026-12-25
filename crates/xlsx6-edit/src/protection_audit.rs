use xlsx6_grid::{CalcError, CellAddr, CellRect, CellValue, SheetId};

mod audit_ops;
mod flash_fill;

/// Per-cell protection flags controlling edit locking and formula bar visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellProtectionFlags {
    pub locked: bool,
    pub formula_hidden: bool,
}

impl Default for CellProtectionFlags {
    fn default() -> Self {
        Self {
            locked: true,
            formula_hidden: false,
        }
    }
}

/// Named range exempted from sheet protection, optionally guarded by its own password hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedEditRange {
    pub title: String,
    pub rect: CellRect,
    pub password_hash_xor16: Option<u16>,
}

/// Worksheet-level protection flags, password hashes, and allowed edit ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetProtectionSpec {
    pub enabled: bool,
    pub legacy_password_hash: Option<u16>,
    pub agile_sha256_salt: Option<Vec<u8>>,
    pub agile_sha256_spin_count: u32,
    pub agile_sha256_digest: Option<[u8; 32]>,
    pub select_locked_cells: bool,
    pub select_unlocked_cells: bool,
    pub format_cells: bool,
    pub format_columns: bool,
    pub format_rows: bool,
    pub insert_columns: bool,
    pub insert_rows: bool,
    pub insert_hyperlinks: bool,
    pub delete_columns: bool,
    pub delete_rows: bool,
    pub sort: bool,
    pub auto_filter: bool,
    pub pivot_tables: bool,
    pub objects: bool,
    pub scenarios: bool,
    pub allow_edit_ranges: Vec<ProtectedEditRange>,
}

impl Default for SheetProtectionSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            legacy_password_hash: None,
            agile_sha256_salt: None,
            agile_sha256_spin_count: 100_000,
            agile_sha256_digest: None,
            select_locked_cells: true,
            select_unlocked_cells: true,
            format_cells: false,
            format_columns: false,
            format_rows: false,
            insert_columns: false,
            insert_rows: false,
            insert_hyperlinks: false,
            delete_columns: false,
            delete_rows: false,
            sort: false,
            auto_filter: false,
            pivot_tables: false,
            objects: true,
            scenarios: true,
            allow_edit_ranges: Vec::new(),
        }
    }
}

/// Workbook-level structure and window protection settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkbookProtectionSpec {
    pub lock_structure: bool,
    pub lock_windows: bool,
    pub legacy_password_hash: Option<u16>,
}

/// Computes the ECMA-376 legacy 16-bit XOR password hash for worksheet or workbook protection.
pub fn ecma376_legacy_password_hash(password: &str) -> u16 {
    let utf16: Vec<u16> = password.encode_utf16().collect();
    if utf16.is_empty() {
        return 0;
    }
    let mut hash: u16 = 0;
    for &ch in utf16.iter().rev() {
        let low14 = (hash >> 14) & 0x0001;
        let shifted = (hash << 1) & 0x7FFF;
        hash = (shifted | low14) ^ ch;
    }
    let low14 = (hash >> 14) & 0x0001;
    let shifted = (hash << 1) & 0x7FFF;
    hash = (shifted | low14) ^ (utf16.len() as u16) ^ 0xCE4B;
    hash
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Computes a pure-Rust FIPS 180-4 SHA-256 digest of `data`.
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (wi, word_bytes) in w.iter_mut().take(16).zip(chunk.chunks_exact(4)) {
            *wi = u32::from_be_bytes([word_bytes[0], word_bytes[1], word_bytes[2], word_bytes[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (idx, word) in h.iter().enumerate() {
        let bytes = word.to_be_bytes();
        out[idx * 4..idx * 4 + 4].copy_from_slice(&bytes);
    }
    out
}

/// Computes an ECMA-376 Agile SHA-256 salted iterated password digest with `spin_count` rounds.
pub fn ecma376_agile_sha256_password_digest(
    password: &str,
    salt: &[u8],
    spin_count: u32,
) -> [u8; 32] {
    let mut initial = Vec::with_capacity(salt.len() + password.len() * 2);
    initial.extend_from_slice(salt);
    for u in password.encode_utf16() {
        initial.extend_from_slice(&u.to_le_bytes());
    }
    let mut cur = sha256_digest(&initial);
    let mut buf = [0u8; 36];
    for iter in 0..spin_count {
        buf[0..32].copy_from_slice(&cur);
        buf[32..36].copy_from_slice(&iter.to_le_bytes());
        cur = sha256_digest(&buf);
    }
    cur
}

/// Fully qualified cell reference reported by precedent, dependent, and cycle tracers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AuditCellRef {
    pub sheet: SheetId,
    pub sheet_name: String,
    pub addr: CellAddr,
}

/// Node in a step-by-step formula evaluation tree showing sub-expression text and value.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaStepEvalNode {
    pub expr_a1: String,
    pub evaluated: CellValue,
    pub children: Vec<FormulaStepEvalNode>,
}

/// Category of diagnostic issue discovered by `WorkbookEngine::audit_workbook_health`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkbookAuditIssueKind {
    ErrorCell(CalcError),
    CircularReference,
    NumberStoredAsText,
    InconsistentColumnFormula,
    EmptyOrInvalidDefinedName(String),
    VolatileFormulaHotspot,
    UnreferencedFormulaOutput,
    SpillBlocked,
}

/// Single diagnostic finding emitted by a workbook health audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbookAuditIssue {
    pub sheet: Option<SheetId>,
    pub addr: Option<CellAddr>,
    pub kind: WorkbookAuditIssueKind,
    pub summary: String,
}

/// Aggregate cell counts, circular reference cycles, and diagnostic findings for a workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbookHealthReport {
    pub total_sheets: usize,
    pub total_populated_cells: usize,
    pub total_formula_cells: usize,
    pub total_error_cells: usize,
    pub circular_cycles: Vec<Vec<AuditCellRef>>,
    pub issues: Vec<WorkbookAuditIssue>,
}

/// Case conversion mode applied by `transform_range_text_case`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextCaseTransform {
    Upper,
    Lower,
    ProperTitle,
    Sentence,
}

/// Target parsing format for an output column in Text-to-Columns splitting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnParseFormat {
    General,
    Text,
    DateYmd,
    DateMdy,
    DateDmy,
    SkipColumn,
}

/// Splitting rule (delimited or fixed-width) for Text-to-Columns operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextSplitMode {
    Delimited {
        delimiters: Vec<char>,
        treat_consecutive_as_one: bool,
        text_qualifier: Option<char>,
    },
    FixedWidth {
        break_char_positions: Vec<usize>,
    },
}

/// Specification combining split mode and per-column parse formats for Text-to-Columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextToColumnsSpec {
    pub mode: TextSplitMode,
    pub column_formats: Vec<ColumnParseFormat>,
}

/// Row counts reported after deduplicating a worksheet range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeduplicateReport {
    pub rows_inspected: u32,
    pub duplicate_rows_removed: u32,
    pub unique_rows_remaining: u32,
}
