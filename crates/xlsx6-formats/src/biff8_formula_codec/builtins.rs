use xlsx6_grid::CalcError;

use super::Biff8FunctionEntry;

/// Standard spreadsheet BIFF8 built-in function table (`Ftab` indices 0..=367).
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

pub(super) fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let sl = buf.get(off..end)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

pub(super) fn read_f64(buf: &[u8], off: usize) -> Option<f64> {
    let end = off.checked_add(8)?;
    let sl = buf.get(off..end)?;
    Some(f64::from_le_bytes([
        sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7],
    ]))
}

/// Decode a BIFF8 `ShortXLUnicodeString` (1-byte cch + 1-byte flags + chars)
/// used inside `PtgStr` (0x17). Returns `(decoded_string, total_bytes_consumed)`.
pub fn decode_biff8_short_string(buf: &[u8], off: usize) -> Option<(String, usize)> {
    let cch = *buf.get(off)? as usize;
    let flags_off = off.checked_add(1)?;
    let flags = *buf.get(flags_off)?;
    let is_utf16 = (flags & 0x01) != 0;
    let payload_start = off.checked_add(2)?;
    if is_utf16 {
        let byte_len = cch.checked_mul(2)?;
        let end = payload_start.checked_add(byte_len)?;
        let slice = buf.get(payload_start..end)?;
        let mut units = Vec::with_capacity(cch);
        for i in 0..cch {
            units.push(u16::from_le_bytes([slice[i * 2], slice[i * 2 + 1]]));
        }
        Some((String::from_utf16_lossy(&units), 2 + byte_len))
    } else {
        let end = payload_start.checked_add(cch)?;
        let slice = buf.get(payload_start..end)?;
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
