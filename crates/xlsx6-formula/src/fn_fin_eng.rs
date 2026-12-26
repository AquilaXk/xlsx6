use crate::fn_datetime::fn_yearfrac;
use crate::normalize_excel_f64;
use xlsx6_grid::{CalcError, CellValue};

const BIT48_MAX: u64 = (1u64 << 48) - 1;

fn check_u48(n: f64) -> Result<u64, CalcError> {
    if n < 0.0 || !n.is_finite() || n.fract() != 0.0 {
        if n >= 0.0 && n <= BIT48_MAX as f64 && (n - n.round()).abs() <= 1e-12 {
            return Ok(n.round() as u64);
        }
        return Err(CalcError::Num);
    }
    let u = n as u64;
    if u > BIT48_MAX {
        return Err(CalcError::Num);
    }
    Ok(u)
}

/// 48-bit hardware register bitwise operations (`BITAND`, `BITOR`, `BITXOR`, `BITLSHIFT`, `BITRSHIFT`).
pub fn eval_bitwise(name: &str, args: &[f64]) -> Result<f64, CalcError> {
    if args.len() != 2 {
        return Err(CalcError::Value);
    }
    let a = check_u48(args[0])?;
    match name {
        "BITAND" => Ok((a & check_u48(args[1])?) as f64),
        "BITOR" => Ok((a | check_u48(args[1])?) as f64),
        "BITXOR" => Ok((a ^ check_u48(args[1])?) as f64),
        "BITLSHIFT" => {
            let s = args[1].trunc() as i32;
            if s.abs() > 53 {
                return Err(CalcError::Num);
            }
            if s >= 0 {
                let shifted = a.checked_shl(s as u32).ok_or(CalcError::Num)?;
                if shifted > BIT48_MAX {
                    return Err(CalcError::Num);
                }
                Ok(shifted as f64)
            } else {
                Ok((a >> ((-s) as u32)) as f64)
            }
        }
        "BITRSHIFT" => {
            let s = args[1].trunc() as i32;
            if s.abs() > 53 {
                return Err(CalcError::Num);
            }
            if s >= 0 {
                Ok((a >> (s as u32)) as f64)
            } else {
                let shifted = a.checked_shl((-s) as u32).ok_or(CalcError::Num)?;
                if shifted > BIT48_MAX {
                    return Err(CalcError::Num);
                }
                Ok(shifted as f64)
            }
        }
        _ => Err(CalcError::Name),
    }
}

pub fn fn_base(num_f: f64, radix_f: f64, min_len_opt: Option<f64>) -> Result<String, CalcError> {
    if !(0.0..9_007_199_254_740_992.0).contains(&num_f) {
        return Err(CalcError::Num);
    }
    let radix = radix_f.trunc() as u32;
    if !(2..=36).contains(&radix) {
        return Err(CalcError::Num);
    }
    let min_len = match min_len_opt {
        Some(m) => {
            if m < 0.0 || m.trunc() > 255.0 {
                return Err(CalcError::Num);
            }
            m.trunc() as usize
        }
        None => 0,
    };
    let mut n = num_f.trunc() as u64;
    if n == 0 && min_len_opt == Some(0.0) {
        return Ok(String::new());
    }
    let mut digits = Vec::new();
    if n == 0 {
        digits.push(b'0');
    } else {
        while n > 0 {
            let d = (n % (radix as u64)) as u8;
            digits.push(if d < 10 { b'0' + d } else { b'A' + (d - 10) });
            n /= radix as u64;
        }
        digits.reverse();
    }
    if digits.len() > 255 {
        return Err(CalcError::Num);
    }
    let mut out = String::with_capacity(digits.len().max(min_len));
    if min_len > digits.len() {
        for _ in 0..(min_len - digits.len()) {
            out.push('0');
        }
    }
    for b in digits {
        out.push(b as char);
    }
    Ok(out)
}

pub fn fn_decimal(text: &str, radix_f: f64) -> Result<f64, CalcError> {
    if text.chars().count() > 255 {
        return Err(CalcError::Value);
    }
    let radix = radix_f.trunc() as u32;
    if !(2..=36).contains(&radix) {
        return Err(CalcError::Num);
    }
    let trimmed = text.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() {
        return Ok(0.0);
    }
    let mut acc = 0.0f64;
    for b in trimmed.bytes() {
        let val = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'A'..=b'Z' => (b - b'A' + 10) as u32,
            b'a'..=b'z' => (b - b'a' + 10) as u32,
            _ => return Err(CalcError::Num),
        };
        if val >= radix {
            return Err(CalcError::Num);
        }
        acc = acc * (radix as f64) + (val as f64);
        if !acc.is_finite() {
            return Err(CalcError::Num);
        }
    }
    Ok(normalize_excel_f64(acc))
}

/// Signed two's-complement spreadsheet engineering radix converters (`DEC2BIN`, `BIN2DEC`, `DEC2HEX`, `HEX2DEC`, `DEC2OCT`, `OCT2DEC`, etc.).
pub fn dec_to_twos_radix(
    n_f: f64,
    radix: u32,
    max_bits: u32,
    places: Option<f64>,
) -> Result<String, CalcError> {
    let p = match places {
        Some(pf) => {
            if pf < 1.0 || pf.trunc() > 10.0 {
                return Err(CalcError::Num);
            }
            Some(pf.trunc() as usize)
        }
        None => None,
    };
    let limit = 1i64 << (max_bits - 1);
    let n = n_f.trunc() as i64;
    if n < -limit || n >= limit {
        return Err(CalcError::Num);
    }
    if n < 0 {
        let unsigned = ((1u64 << max_bits) as i64 + n) as u64;
        return format_u64_radix(unsigned, radix, None);
    }
    format_u64_radix(n as u64, radix, p)
}

fn format_u64_radix(mut val: u64, radix: u32, places: Option<usize>) -> Result<String, CalcError> {
    let mut buf = Vec::new();
    if val == 0 {
        buf.push(b'0');
    } else {
        while val > 0 {
            let d = (val % (radix as u64)) as u8;
            buf.push(if d < 10 { b'0' + d } else { b'A' + (d - 10) });
            val /= radix as u64;
        }
        buf.reverse();
    }
    if let Some(p) = places {
        if buf.len() > p {
            return Err(CalcError::Num);
        }
        let mut out = "0".repeat(p - buf.len());
        out.push_str(std::str::from_utf8(&buf).unwrap_or(""));
        Ok(out)
    } else {
        Ok(String::from_utf8(buf).unwrap_or_default())
    }
}

pub fn twos_radix_to_dec(
    text: &str,
    radix: u32,
    max_chars: usize,
    max_bits: u32,
) -> Result<f64, CalcError> {
    let s = text.trim();
    if s.is_empty() || s.len() > max_chars {
        return Err(CalcError::Num);
    }
    let mut acc = 0u64;
    for b in s.bytes() {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'A'..=b'F' => (b - b'A' + 10) as u32,
            b'a'..=b'f' => (b - b'a' + 10) as u32,
            _ => return Err(CalcError::Num),
        };
        if d >= radix {
            return Err(CalcError::Num);
        }
        acc = acc * (radix as u64) + (d as u64);
    }
    let sign_bit = 1u64 << (max_bits - 1);
    let full = 1u64 << max_bits;
    if acc >= sign_bit {
        Ok(-((full - acc) as f64))
    } else {
        Ok(acc as f64)
    }
}

pub fn parse_complex_str(s: &str) -> Result<(f64, f64), CalcError> {
    let t = s.trim();
    if t.is_empty() {
        return Err(CalcError::Num);
    }
    if let Ok(re) = t.parse::<f64>() {
        return Ok((re, 0.0));
    }
    let last = t.as_bytes()[t.len() - 1];
    if last != b'i' && last != b'j' {
        return Err(CalcError::Num);
    }
    let core = &t[..t.len() - 1];
    if core.is_empty() || core == "+" {
        return Ok((0.0, 1.0));
    }
    if core == "-" {
        return Ok((0.0, -1.0));
    }
    let mut split_idx = None;
    let cb = core.as_bytes();
    for idx in (1..cb.len()).rev() {
        if (cb[idx] == b'+' || cb[idx] == b'-') && cb[idx - 1] != b'e' && cb[idx - 1] != b'E' {
            split_idx = Some(idx);
            break;
        }
    }
    if let Some(pos) = split_idx {
        let re: f64 = core[..pos].parse().map_err(|_| CalcError::Num)?;
        let im_part = &core[pos..];
        let im: f64 = if im_part == "+" {
            1.0
        } else if im_part == "-" {
            -1.0
        } else {
            im_part.parse().map_err(|_| CalcError::Num)?
        };
        Ok((re, im))
    } else {
        let im: f64 = core.parse().map_err(|_| CalcError::Num)?;
        Ok((0.0, im))
    }
}

pub fn fn_convert(val: f64, from_u: &str, to_u: &str) -> Result<f64, CalcError> {
    if from_u == to_u {
        return Ok(val);
    }
    if let Some(temp) = convert_temperature(val, from_u, to_u) {
        return Ok(normalize_excel_f64(temp));
    }
    let (cat1, f1) = resolve_unit_factor(from_u).ok_or(CalcError::NotAvailable)?;
    let (cat2, f2) = resolve_unit_factor(to_u).ok_or(CalcError::NotAvailable)?;
    if cat1 != cat2 {
        return Err(CalcError::NotAvailable);
    }
    Ok(normalize_excel_f64(val * f1 / f2))
}

fn convert_temperature(val: f64, from_u: &str, to_u: &str) -> Option<f64> {
    let si_kelvin_mult = |u: &str| -> Option<f64> {
        const PFX: &[(&str, f64)] = &[
            ("da", 1e1),
            ("Y", 1e24),
            ("Z", 1e21),
            ("E", 1e18),
            ("P", 1e15),
            ("T", 1e12),
            ("G", 1e9),
            ("M", 1e6),
            ("k", 1e3),
            ("h", 1e2),
            ("e", 1e1),
            ("d", 1e-1),
            ("c", 1e-2),
            ("m", 1e-3),
            ("u", 1e-6),
            ("n", 1e-9),
            ("p", 1e-12),
            ("f", 1e-15),
            ("a", 1e-18),
            ("z", 1e-21),
            ("y", 1e-24),
        ];
        if matches!(u, "K" | "kel") {
            return Some(1.0);
        }
        for &(p, m) in PFX {
            if let Some(rest) = u.strip_prefix(p) {
                if matches!(rest, "K" | "kel") {
                    return Some(m);
                }
            }
        }
        None
    };
    let to_kelvin = |v: f64, u: &str| -> Option<f64> {
        if let Some(km) = si_kelvin_mult(u) {
            return Some(v * km);
        }
        match u {
            "C" | "cel" => Some(v + 273.15),
            "F" | "fah" => Some((v - 32.0) * 5.0 / 9.0 + 273.15),
            "Rank" => Some(v * 5.0 / 9.0),
            "Reau" => Some(v * 1.25 + 273.15),
            _ => None,
        }
    };
    let k = to_kelvin(val, from_u)?;
    if let Some(km) = si_kelvin_mult(to_u) {
        return Some(k / km);
    }
    match to_u {
        "C" | "cel" => Some(k - 273.15),
        "F" | "fah" => Some((k - 273.15) * 9.0 / 5.0 + 32.0),
        "Rank" => Some(k * 9.0 / 5.0),
        "Reau" => Some((k - 273.15) * 0.8),
        _ => None,
    }
}

fn resolve_unit_factor(u: &str) -> Option<(&'static str, f64)> {
    if let Some((cat, f, _)) = exact_unit_table(u) {
        return Some((cat, f));
    }
    const BIN_PREFIXES: &[(&str, f64)] = &[
        ("Yi", 1_208_925_819_614_629_174_706_176.0),
        ("Zi", 1_180_591_620_717_411_303_424.0),
        ("Ei", 1_152_921_504_606_846_976.0),
        ("Pi", 1_125_899_906_842_624.0),
        ("Ti", 1_099_511_627_776.0),
        ("Gi", 1_073_741_824.0),
        ("Mi", 1_048_576.0),
        ("ki", 1024.0),
        ("Ki", 1024.0),
    ];
    for &(bpfx, bmult) in BIN_PREFIXES {
        if let Some(rest) = u.strip_prefix(bpfx) {
            if matches!(rest, "bit" | "byte") {
                if let Some((cat, bf, _)) = exact_unit_table(rest) {
                    return Some((cat, bf * bmult));
                }
            }
        }
    }
    const SI_PREFIXES: &[(&str, f64)] = &[
        ("da", 1e1),
        ("Y", 1e24),
        ("Z", 1e21),
        ("E", 1e18),
        ("P", 1e15),
        ("T", 1e12),
        ("G", 1e9),
        ("M", 1e6),
        ("k", 1e3),
        ("h", 1e2),
        ("e", 1e1),
        ("d", 1e-1),
        ("c", 1e-2),
        ("m", 1e-3),
        ("u", 1e-6),
        ("n", 1e-9),
        ("p", 1e-12),
        ("f", 1e-15),
        ("a", 1e-18),
        ("z", 1e-21),
        ("y", 1e-24),
    ];
    for &(pfx, mult) in SI_PREFIXES {
        if let Some(rest) = u.strip_prefix(pfx) {
            if matches!(rest, "ly2" | "ly^2" | "ly3" | "ly^3" | "psi" | "Torr") {
                continue;
            }
            if let Some((cat, base_f, si_dim)) = exact_unit_table(rest) {
                if si_dim > 0 || matches!(rest, "mph" | "uk_pt") {
                    let dim = if si_dim > 0 { si_dim } else { 1 };
                    return Some((cat, base_f * mult.powi(dim)));
                }
            }
        }
    }
    None
}

fn exact_unit_table(u: &str) -> Option<(&'static str, f64, i32)> {
    const LY: f64 = 9_460_730_472_580_800.0;
    const PARSEC: f64 = 3.085_677_581_281_553_2e16;
    const PICAPT: f64 = 0.0254 / 72.0;
    match u {
        "g" => Some(("mass", 1.0, 1)),
        "u" => Some(("mass", 1.660_538_782e-24, 1)),
        "sg" => Some(("mass", 14_593.902_937_206_363, 0)),
        "lbm" => Some(("mass", 453.592_37, 0)),
        "ozm" => Some(("mass", 28.349_523_125, 0)),
        "grain" => Some(("mass", 0.064_798_91, 0)),
        "cwt" | "shweight" => Some(("mass", 45_359.237, 0)),
        "uk_cwt" | "lcwt" => Some(("mass", 50_802.345_44, 0)),
        "stone" => Some(("mass", 6_350.293_18, 0)),
        "ton" => Some(("mass", 907_184.74, 0)),
        "brton" | "LTON" | "uk_ton" => Some(("mass", 1_016_046.908_8, 0)),

        "m" => Some(("len", 1.0, 1)),
        "mi" => Some(("len", 1609.344, 0)),
        "Nmi" => Some(("len", 1852.0, 0)),
        "in" => Some(("len", 0.0254, 0)),
        "ft" => Some(("len", 0.3048, 0)),
        "yd" => Some(("len", 0.9144, 0)),
        "ang" => Some(("len", 1e-10, 1)),
        "ell" => Some(("len", 1.143, 0)),
        "ly" => Some(("len", LY, 1)),
        "parsec" | "pc" => Some(("len", PARSEC, 1)),
        "Picapt" | "Pica" => Some(("len", PICAPT, 0)),
        "pica" => Some(("len", 0.0254 / 6.0, 0)),
        "survey_mi" => Some(("len", 1_609.347_218_694_437_3, 0)),

        "sec" | "s" => Some(("time", 1.0, 1)),
        "mn" | "min" => Some(("time", 60.0, 0)),
        "hr" => Some(("time", 3600.0, 0)),
        "day" | "d" => Some(("time", 86400.0, 0)),
        "yr" => Some(("time", 365.25 * 86400.0, 0)),

        "m2" | "m^2" => Some(("area", 1.0, 2)),
        "ang2" | "ang^2" => Some(("area", 1e-20, 2)),
        "ly2" | "ly^2" => Some(("area", LY * LY, 2)),
        "ar" => Some(("area", 100.0, 1)),
        "ha" => Some(("area", 10_000.0, 0)),
        "Morgen" => Some(("area", 2500.0, 0)),
        "uk_acre" => Some(("area", 4_046.856_422_4, 0)),
        "us_acre" => Some(("area", 4_046.872_609_874_252, 0)),
        "ft2" | "ft^2" => Some(("area", 0.3048 * 0.3048, 0)),
        "in2" | "in^2" => Some(("area", 0.0254 * 0.0254, 0)),
        "yd2" | "yd^2" => Some(("area", 0.9144 * 0.9144, 0)),
        "mi2" | "mi^2" => Some(("area", 1609.344 * 1609.344, 0)),
        "Nmi2" | "Nmi^2" => Some(("area", 1852.0 * 1852.0, 0)),
        "Picapt2" | "Picapt^2" | "Pica2" | "Pica^2" => Some(("area", PICAPT * PICAPT, 0)),

        "Pa" | "p" => Some(("press", 1.0, 1)),
        "atm" | "at" => Some(("press", 101_325.0, 1)),
        "mmHg" => Some(("press", 133.322, 1)),
        "Torr" => Some(("press", 101_325.0 / 760.0, 1)),
        "psi" => Some(("press", 6_894.757_293_168_362, 1)),

        "m/s" | "m/sec" => Some(("speed", 1.0, 1)),
        "m/h" | "m/hr" => Some(("speed", 1.0 / 3600.0, 1)),
        "mph" => Some(("speed", 1609.344 / 3600.0, 0)),
        "kn" => Some(("speed", 1852.0 / 3600.0, 0)),
        "admkn" => Some(("speed", 0.514_773_333_333_333_3, 0)),

        "bit" => Some(("info", 1.0, 1)),
        "byte" => Some(("info", 8.0, 1)),

        "m3" | "m^3" => Some(("vol", 1.0, 3)),
        "l" | "L" | "lt" => Some(("vol", 0.001, 1)),
        "ang3" | "ang^3" => Some(("vol", 1e-30, 3)),
        "ly3" | "ly^3" => Some(("vol", LY * LY * LY, 3)),
        "tsp" => Some(("vol", 4.928_921_593_75e-6, 0)),
        "tspm" => Some(("vol", 5e-6, 0)),
        "tbs" => Some(("vol", 1.478_676_478_125e-5, 0)),
        "oz" => Some(("vol", 2.957_352_956_25e-5, 0)),
        "cup" => Some(("vol", 2.365_882_365e-4, 0)),
        "pt" | "us_pt" => Some(("vol", 4.731_764_73e-4, 0)),
        "uk_pt" => Some(("vol", 5.682_612_5e-4, 0)),
        "qt" => Some(("vol", 9.463_529_46e-4, 0)),
        "uk_qt" => Some(("vol", 1.136_522_5e-3, 0)),
        "gal" => Some(("vol", 3.785_411_784e-3, 0)),
        "uk_gal" => Some(("vol", 4.546_09e-3, 0)),
        "barrel" => Some(("vol", 0.158_987_294_928, 0)),
        "bushel" => Some(("vol", 0.035_239_070_166_88, 0)),
        "in3" | "in^3" => Some(("vol", 0.0254_f64.powi(3), 0)),
        "ft3" | "ft^3" => Some(("vol", 0.3048_f64.powi(3), 0)),
        "yd3" | "yd^3" => Some(("vol", 0.9144_f64.powi(3), 0)),
        "mi3" | "mi^3" => Some(("vol", 1609.344_f64.powi(3), 0)),
        "Nmi3" | "Nmi^3" => Some(("vol", 1852.0_f64.powi(3), 0)),
        "Picapt3" | "Picapt^3" | "Pica3" | "Pica^3" => Some(("vol", PICAPT.powi(3), 0)),
        "GRT" | "regton" => Some(("vol", 2.831_684_659_2, 0)),
        "MTON" => Some(("vol", 1.132_673_863_68, 0)),

        "T" => Some(("mag", 1.0, 1)),
        "ga" => Some(("mag", 1e-4, 1)),

        "W" | "w" => Some(("power", 1.0, 1)),
        "HP" | "h" => Some(("power", 745.699_871_582_270_2, 0)),
        "PS" => Some(("power", 735.498_75, 0)),

        "J" | "j" => Some(("energy", 1.0, 1)),
        "e" => Some(("energy", 1e-7, 1)),
        "c" => Some(("energy", 4.184, 1)),
        "cal" => Some(("energy", 4.1868, 1)),
        "eV" | "ev" => Some(("energy", 1.602_176_487e-19, 1)),
        "HPh" | "hh" => Some(("energy", 2_684_519.537_696_173, 0)),
        "Wh" | "wh" => Some(("energy", 3600.0, 1)),
        "flb" => Some(("energy", 1.355_817_948_331_4, 0)),
        "BTU" | "btu" => Some(("energy", 1_055.055_852_62, 0)),

        "N" => Some(("force", 1.0, 1)),
        "dyn" | "dy" => Some(("force", 1e-5, 1)),
        "lbf" => Some(("force", 4.448_221_615_260_5, 0)),
        "pond" => Some(("force", 0.009_806_65, 1)),

        _ => None,
    }
}

pub fn fn_pmt(rate: f64, nper: f64, pv: f64, fv: f64, pay_type: f64) -> Result<f64, CalcError> {
    if nper == 0.0 {
        return Err(CalcError::Num);
    }
    if rate <= -1.0 {
        return Err(CalcError::Num);
    }
    let t = if pay_type != 0.0 { 1.0 } else { 0.0 };
    if rate == 0.0 {
        return Ok(normalize_excel_f64(-(pv + fv) / nper));
    }
    let (r1, r1_m1) = if rate > -0.5 && rate.abs() < 1e-6 {
        let em1 = (nper * rate.ln_1p()).exp_m1();
        (1.0 + em1, em1)
    } else {
        let p = (1.0 + rate).powf(nper);
        (p, p - 1.0)
    };
    if !r1.is_finite() || r1_m1 == 0.0 || (1.0 + rate * t) == 0.0 {
        return Err(CalcError::Num);
    }
    let res = -rate * (pv * r1 + fv) / ((1.0 + rate * t) * r1_m1);
    if !res.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(res))
}

pub fn fn_fv(rate: f64, nper: f64, pmt: f64, pv: f64, pay_type: f64) -> Result<f64, CalcError> {
    let t = if pay_type != 0.0 { 1.0 } else { 0.0 };
    if rate == 0.0 {
        return Ok(normalize_excel_f64(-pv - pmt * nper));
    }
    if rate == -1.0 && nper < 0.0 {
        return Err(CalcError::DivZero);
    }
    let p = (1.0 + rate).powf(nper);
    let (r1, r1_m1) = (p, p - 1.0);
    if !r1.is_finite() {
        return Err(CalcError::Num);
    }
    let res = -pv * r1 - pmt * (1.0 + rate * t) * r1_m1 / rate;
    if !res.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(res))
}

pub fn fn_pv(rate: f64, nper: f64, pmt: f64, fv: f64, pay_type: f64) -> Result<f64, CalcError> {
    let t = if pay_type != 0.0 { 1.0 } else { 0.0 };
    if rate == 0.0 {
        return Ok(normalize_excel_f64(-fv - pmt * nper));
    }
    if rate == -1.0 {
        return Err(CalcError::DivZero);
    }
    let r1 = (1.0 + rate).powf(nper);
    if !r1.is_finite() || r1 == 0.0 {
        return Err(CalcError::Num);
    }
    let res = (-fv - pmt * (1.0 + rate * t) * (r1 - 1.0) / rate) / r1;
    Ok(normalize_excel_f64(res))
}

pub fn fn_ipmt(
    rate: f64,
    per: f64,
    nper: f64,
    pv: f64,
    fv: f64,
    pay_type: f64,
) -> Result<f64, CalcError> {
    if per < 1.0 || per >= nper + 1.0 {
        return Err(CalcError::Num);
    }
    let t = if pay_type != 0.0 { 1.0 } else { 0.0 };
    if t == 1.0 && (per - 1.0).abs() < 1e-12 {
        return Ok(0.0);
    }
    let pmt = fn_pmt(rate, nper, pv, fv, t)?;
    let balance = if t == 1.0 {
        fn_fv(rate, per - 2.0, pmt, pv, 1.0)? - pmt
    } else {
        fn_fv(rate, per - 1.0, pmt, pv, 0.0)?
    };
    Ok(normalize_excel_f64(balance * rate))
}

pub fn fn_ppmt(
    rate: f64,
    per: f64,
    nper: f64,
    pv: f64,
    fv: f64,
    pay_type: f64,
) -> Result<f64, CalcError> {
    let pmt = fn_pmt(rate, nper, pv, fv, pay_type)?;
    let ipmt = fn_ipmt(rate, per, nper, pv, fv, pay_type)?;
    Ok(normalize_excel_f64(pmt - ipmt))
}

pub fn fn_nper(rate: f64, pmt: f64, pv: f64, fv: f64, pay_type: f64) -> Result<f64, CalcError> {
    let t = if pay_type != 0.0 { 1.0 } else { 0.0 };
    if rate == 0.0 {
        if pmt == 0.0 {
            return Err(CalcError::DivZero);
        }
        return Ok(normalize_excel_f64(-(pv + fv) / pmt));
    }
    let p = pmt * (1.0 + rate * t);
    let num = p - fv * rate;
    let den = pv * rate + p;
    if den == 0.0 || num / den <= 0.0 || 1.0 + rate <= 0.0 {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64((num / den).ln() / (1.0 + rate).ln()))
}

pub fn fn_npv(rate: f64, flows: &[f64]) -> Result<f64, CalcError> {
    if rate == -1.0 {
        return Err(CalcError::DivZero);
    }
    let mut sum = 0.0f64;
    let base = 1.0 + rate;
    let mut denom = base;
    for &cf in flows {
        sum += cf / denom;
        denom *= base;
    }
    if !sum.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(sum))
}

pub fn fn_irr(flows: &[f64], guess: f64) -> Result<f64, CalcError> {
    if guess <= -1.0 {
        return Err(CalcError::Value);
    }
    let last_nz = match flows.iter().rposition(|&x| x != 0.0) {
        Some(idx) => idx,
        None => return Err(CalcError::Num),
    };
    let trimmed = &flows[..=last_nz];
    let has_pos = trimmed.iter().any(|&x| x > 0.0);
    let has_neg = trimmed.iter().any(|&x| x < 0.0);
    if !has_pos || !has_neg {
        return Err(CalcError::Num);
    }
    let eval_npv = |rate: f64| -> (f64, f64) {
        let b = 1.0 + rate;
        let mut f = 0.0f64;
        let mut df = 0.0f64;
        let mut inv_p = 1.0f64;
        for (i, &cf) in trimmed.iter().enumerate() {
            if cf != 0.0 {
                f += cf * inv_p;
                if i > 0 {
                    df -= (i as f64) * cf * inv_p / b;
                }
            }
            inv_p /= b;
        }
        (f, df)
    };
    for &start_r in &[guess, 0.1, 0.0, -0.5, 0.5] {
        let mut r = start_r;
        for _ in 0..100 {
            if r <= -0.999_999_999 {
                r = -0.999_999;
            }
            let (f, df) = eval_npv(r);
            if !f.is_finite() || !df.is_finite() {
                r *= 0.5;
                continue;
            }
            if f.abs() < 1e-14 && df.abs() > 1e-18 {
                let step = f / df;
                if step.abs() <= 1e-13 * r.abs().max(1.0) {
                    return Ok(normalize_excel_f64(r - step));
                }
            }
            if df.abs() < 1e-18 {
                break;
            }
            let step = (f / df).clamp(-0.9 * (1.0 + r), 2.0 + r.abs());
            let next_r = r - step;
            if (next_r - r).abs() <= 1e-13 * (1.0 + r.abs()) {
                let (fnx, _) = eval_npv(next_r);
                if fnx.abs() < 1e-7 {
                    return Ok(normalize_excel_f64(next_r));
                }
            }
            r = next_r;
        }
    }
    Err(CalcError::Num)
}

pub fn fn_mirr(flows: &[f64], fin_rate: f64, reinv_rate: f64) -> Result<f64, CalcError> {
    let n = flows.len();
    if n < 2 {
        return Err(CalcError::DivZero);
    }
    let mut pv_neg = 0.0f64;
    let mut fv_pos = 0.0f64;
    for (i, &cf) in flows.iter().enumerate() {
        if cf < 0.0 {
            if i == 0 {
                pv_neg += cf;
            } else {
                if fin_rate == -1.0 {
                    return Err(CalcError::DivZero);
                }
                pv_neg += cf / (1.0 + fin_rate).powi(i as i32);
            }
        } else if cf > 0.0 {
            let exp = (n - 1 - i) as i32;
            if exp == 0 {
                fv_pos += cf;
            } else {
                if reinv_rate == -1.0 {
                    return Err(CalcError::DivZero);
                }
                fv_pos += cf * (1.0 + reinv_rate).powi(exp);
            }
        }
    }
    if pv_neg == 0.0 {
        return Err(CalcError::DivZero);
    }
    let ratio = -fv_pos / pv_neg;
    if ratio < 0.0 {
        return Err(CalcError::Num);
    }
    let res = ratio.powf(1.0 / ((n - 1) as f64)) - 1.0;
    if !res.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(normalize_excel_f64(res))
}

pub fn fn_xnpv(rate: f64, flows: &[f64], dates: &[f64]) -> Result<f64, CalcError> {
    if flows.is_empty() || flows.len() != dates.len() || rate <= 0.0 {
        return Err(CalcError::Num);
    }
    let d0 = dates[0].trunc();
    if d0 < 0.0 {
        return Err(CalcError::Num);
    }
    let mut total = 0.0f64;
    for (&cf, &d_raw) in flows.iter().zip(dates.iter()) {
        let d = d_raw.trunc();
        if d < 0.0 || d < d0 {
            return Err(CalcError::Num);
        }
        let exp = (d - d0) / 365.0;
        total += cf / (1.0 + rate).powf(exp);
    }
    Ok(normalize_excel_f64(total))
}

pub fn fn_rate(
    nper: f64,
    pmt: f64,
    pv: f64,
    fv: f64,
    pay_type: f64,
    guess: f64,
) -> Result<f64, CalcError> {
    if guess <= -1.0 {
        return Err(CalcError::Value);
    }
    if nper <= 0.0 {
        return Err(CalcError::Num);
    }
    let t = if pay_type != 0.0 { 1.0 } else { 0.0 };
    let mut r = guess;
    for _ in 0..100 {
        if r <= -1.0 {
            return Err(CalcError::Num);
        }
        let next = if r.abs() < 1e-10 {
            let f = pv + pmt * nper + fv;
            let df = pv * nper + pmt * nper * (nper - 1.0 + 2.0 * t) * 0.5;
            if df.abs() < 1e-15 {
                return Err(CalcError::Num);
            }
            r - f / df
        } else {
            let y = (1.0 + r).powf(nper);
            if !y.is_finite() {
                return Err(CalcError::Num);
            }
            let f = pv * y + pmt * (1.0 + r * t) * (y - 1.0) / r + fv;
            let dy = nper * (1.0 + r).powf(nper - 1.0);
            let df = pv * dy
                + pmt * t * (y - 1.0) / r
                + pmt * (1.0 + r * t) * (dy * r - (y - 1.0)) / (r * r);
            if df.abs() < 1e-15 {
                return Err(CalcError::Num);
            }
            r - f / df
        };
        if next <= -1.0 {
            return Err(CalcError::Num);
        }
        if (next - r).abs() < 1e-7 {
            return Ok(normalize_excel_f64(next));
        }
        r = next;
    }
    Err(CalcError::Num)
}

pub fn eval_simple_financial(name: &str, args: &[f64], date_1904: bool) -> Option<CellValue> {
    let wrap = |r: Result<f64, CalcError>| match r {
        Ok(v) if v.is_finite() => CellValue::Number(normalize_excel_f64(v)),
        Ok(_) => CellValue::Error(CalcError::Num),
        Err(e) => CellValue::Error(e),
    };
    match name {
        "EFFECT" => (args.len() == 2).then(|| {
            let (nom, npery) = (args[0], args[1].trunc());
            if nom <= 0.0 || npery < 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                wrap(Ok((1.0 + nom / npery).powf(npery) - 1.0))
            }
        }),
        "NOMINAL" => (args.len() == 2).then(|| {
            let (eff, npery) = (args[0], args[1].trunc());
            if eff <= 0.0 || npery < 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                wrap(Ok(npery * ((1.0 + eff).powf(1.0 / npery) - 1.0)))
            }
        }),
        "RRI" => (args.len() == 3).then(|| {
            let (nper, pv, fv) = (args[0], args[1], args[2]);
            if nper <= 0.0 || pv == 0.0 || fv / pv < 0.0 {
                if fv == 0.0 && pv > 0.0 {
                    return CellValue::Number(-1.0);
                }
                CellValue::Error(CalcError::Num)
            } else {
                wrap(Ok((fv / pv).powf(1.0 / nper) - 1.0))
            }
        }),
        "PDURATION" => (args.len() == 3).then(|| {
            let (rate, pv, fv) = (args[0], args[1], args[2]);
            if rate <= 0.0 || pv <= 0.0 || fv <= 0.0 {
                CellValue::Error(CalcError::Num)
            } else {
                wrap(Ok((fv.ln() - pv.ln()) / (1.0 + rate).ln()))
            }
        }),
        "SLN" => (args.len() == 3).then(|| {
            if args[2] == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                wrap(Ok((args[0] - args[1]) / args[2]))
            }
        }),
        "SYD" => (args.len() == 4).then(|| {
            let (cost, salvage, life, per) = (args[0], args[1], args[2], args[3]);
            if life <= 0.0 || per <= 0.0 || per > life {
                CellValue::Error(CalcError::Num)
            } else {
                wrap(Ok(
                    (cost - salvage) * (life - per + 1.0) * 2.0 / (life * (life + 1.0))
                ))
            }
        }),
        "ISPMT" => (args.len() == 4).then(|| {
            let (rate, per, nper, pv) = (args[0], args[1], args[2], args[3]);
            if nper == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                wrap(Ok(pv * rate * (per / nper - 1.0)))
            }
        }),
        "DOLLARDE" => (args.len() == 2).then(|| {
            let (fd, frac) = (args[0], args[1].trunc());
            if frac < 1.0 {
                return if frac == 0.0 {
                    CellValue::Error(CalcError::DivZero)
                } else {
                    CellValue::Error(CalcError::Num)
                };
            }
            let digits = 10f64.powi((frac.log10().ceil() as i32).max(1));
            let i_part = fd.trunc();
            let rem = fd - i_part;
            wrap(Ok(i_part + (rem * digits) / frac))
        }),
        "DOLLARFR" => (args.len() == 2).then(|| {
            let (dd, frac) = (args[0], args[1].trunc());
            if frac < 1.0 {
                return if frac == 0.0 {
                    CellValue::Error(CalcError::DivZero)
                } else {
                    CellValue::Error(CalcError::Num)
                };
            }
            let digits = 10f64.powi((frac.log10().ceil() as i32).max(1));
            let i_part = dd.trunc();
            let rem = dd - i_part;
            wrap(Ok(i_part + (rem * frac) / digits))
        }),
        "__LEGACY_ACCRINTM_UNUSED" => {
            if args.len() < 4 || args.len() > 5 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let (issue, settle, rate, par) = (args[0].floor(), args[1].floor(), args[2], args[3]);
            let basis = if args.len() == 5 {
                args[4].trunc() as i32
            } else {
                0
            };
            if rate <= 0.0 || par <= 0.0 || issue >= settle || !(0..=4).contains(&basis) {
                return Some(CellValue::Error(CalcError::Num));
            }
            Some(wrap(
                fn_yearfrac(issue, settle, basis, date_1904).map(|yf| par * rate * yf),
            ))
        }
        "INTRATE" => {
            if args.len() < 4 || args.len() > 5 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let (settle, mat, inv, red) = (args[0].floor(), args[1].floor(), args[2], args[3]);
            let basis = if args.len() == 5 {
                args[4].trunc() as i32
            } else {
                0
            };
            if inv <= 0.0 || red <= 0.0 || settle >= mat || !(0..=4).contains(&basis) {
                return Some(CellValue::Error(CalcError::Num));
            }
            Some(wrap(fn_yearfrac(settle, mat, basis, date_1904).and_then(
                |yf| {
                    if yf == 0.0 {
                        Err(CalcError::DivZero)
                    } else {
                        Ok((red - inv) / inv / yf)
                    }
                },
            )))
        }
        "DISC" => {
            if args.len() < 4 || args.len() > 5 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let (settle, mat, pr, red) = (args[0].floor(), args[1].floor(), args[2], args[3]);
            let basis = if args.len() == 5 {
                args[4].trunc() as i32
            } else {
                0
            };
            if pr <= 0.0 || red <= 0.0 || settle >= mat || !(0..=4).contains(&basis) {
                return Some(CellValue::Error(CalcError::Num));
            }
            Some(wrap(fn_yearfrac(settle, mat, basis, date_1904).and_then(
                |yf| {
                    if yf == 0.0 {
                        Err(CalcError::DivZero)
                    } else {
                        Ok((red - pr) / red / yf)
                    }
                },
            )))
        }
        _ => None,
    }
}

pub fn format_excel_scalar_num(raw: f64) -> String {
    if raw == 0.0 || !raw.is_finite() {
        return "0".to_owned();
    }
    let sci15 = format!("{:.14e}", raw);
    let parts: Vec<&str> = sci15.split('e').collect();
    if parts.len() == 2 {
        if let Ok(exp) = parts[1].parse::<i32>() {
            let neg = parts[0].starts_with('-');
            let digits_raw = parts[0].trim_start_matches('-').replace('.', "");
            let sig = digits_raw.trim_end_matches('0');
            let sig = if sig.is_empty() { "0" } else { sig };
            let sign_s = if neg { "-" } else { "" };
            if (0..20).contains(&exp) {
                let pos = (exp as usize) + 1;
                if sig.len() <= pos {
                    return format!("{}{}{}", sign_s, sig, "0".repeat(pos - sig.len()));
                } else {
                    return format!("{}{}.{}", sign_s, &sig[..pos], &sig[pos..]);
                }
            } else if (-19..0).contains(&exp) && ((-exp - 1) as usize) + sig.len() <= 20 {
                return format!("{}0.{}{}", sign_s, "0".repeat((-exp - 1) as usize), sig);
            } else if exp < 0 {
                let mant = if sig.len() == 1 {
                    sig.to_owned()
                } else {
                    format!("{}.{}", &sig[..1], &sig[1..])
                };
                return format!("{}{}E-{:02}", sign_s, mant, -exp);
            }
        }
    }
    let v: f64 = sci15.parse().unwrap_or(raw);
    let abs_v = v.abs();
    if v.fract() == 0.0 && abs_v < 1e20 {
        return format!("{:.0}", v);
    }
    if (1e-19..1e20).contains(&abs_v) {
        let plain = format!("{}", v);
        if !plain.contains('e') && !plain.contains('E') {
            let frac_len = plain.find('.').map(|p| plain.len() - p - 1).unwrap_or(0);
            if frac_len <= 19 {
                return plain;
            }
        } else {
            let exp: i32 = plain
                .split(['e', 'E'])
                .nth(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(-99);
            if exp < 0 {
                let mant_digits = plain
                    .split(['e', 'E'])
                    .next()
                    .unwrap_or("")
                    .trim_start_matches('-')
                    .replace('.', "")
                    .trim_end_matches('0')
                    .len() as i32;
                let total_frac = (-exp) + (mant_digits - 1).max(0);
                if total_frac <= 19 {
                    let sign = if v < 0.0 { "-" } else { "" };
                    let digits_only = plain
                        .split(['e', 'E'])
                        .next()
                        .unwrap_or("")
                        .trim_start_matches('-')
                        .replace('.', "");
                    let trimmed = digits_only.trim_end_matches('0');
                    return format!("{}0.{}{}", sign, "0".repeat((-exp - 1) as usize), trimmed);
                }
            }
        }
    }
    let sci = format!("{:.14E}", v);
    if let Some(ep) = sci.find('E') {
        let mant = sci[..ep].trim_end_matches('0').trim_end_matches('.');
        let exp_val: i32 = sci[ep + 1..].parse().unwrap_or(0);
        let esign = if exp_val >= 0 { '+' } else { '-' };
        return format!("{}E{}{:02}", mant, esign, exp_val.abs());
    }
    sci
}

pub fn format_complex_num(re_in: f64, im_in: f64, suffix: &str) -> String {
    let re = if re_in == 0.0 {
        0.0
    } else {
        normalize_excel_f64(re_in)
    };
    let im = if im_in == 0.0 {
        0.0
    } else {
        normalize_excel_f64(im_in)
    };
    let fmt_n = |v: f64| -> String { format_excel_scalar_num(v) };
    if im == 0.0 {
        fmt_n(re)
    } else if re == 0.0 {
        if (im - 1.0).abs() < 1e-12 {
            suffix.to_owned()
        } else if (im + 1.0).abs() < 1e-12 {
            format!("-{}", suffix)
        } else {
            format!("{}{}", fmt_n(im), suffix)
        }
    } else {
        let sign = if im > 0.0 { "+" } else { "-" };
        let ia = im.abs();
        let istr = if (ia - 1.0).abs() < 1e-12 {
            String::new()
        } else {
            fmt_n(ia)
        };
        format!("{}{}{}{}", fmt_n(re), sign, istr, suffix)
    }
}

pub fn c_mul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

pub fn c_div(a: (f64, f64), b: (f64, f64)) -> Result<(f64, f64), CalcError> {
    let denom = b.0 * b.0 + b.1 * b.1;
    if denom == 0.0 {
        return Err(CalcError::Num);
    }
    Ok((
        (a.0 * b.0 + a.1 * b.1) / denom,
        (a.1 * b.0 - a.0 * b.1) / denom,
    ))
}

pub fn eval_unary_complex(name: &str, s: &str) -> Result<CellValue, CalcError> {
    let t = s.trim();
    let suffix = if t.ends_with('j') { "j" } else { "i" };
    let (a, b) = parse_complex_str(t)?;
    let (re, im) = match name {
        "IMARGUMENT" => {
            if a == 0.0 && b == 0.0 {
                return Err(CalcError::DivZero);
            }
            return Ok(CellValue::Number(normalize_excel_f64(b.atan2(a))));
        }
        "IMCONJUGATE" => (a, -b),
        "IMSIN" => (a.sin() * b.cosh(), a.cos() * b.sinh()),
        "IMCOS" => (a.cos() * b.cosh(), -a.sin() * b.sinh()),
        "IMTAN" => {
            let num = (a.sin() * b.cosh(), a.cos() * b.sinh());
            let den = (a.cos() * b.cosh(), -a.sin() * b.sinh());
            c_div(num, den)?
        }
        "IMCOT" => {
            let num = (a.cos() * b.cosh(), -a.sin() * b.sinh());
            let den = (a.sin() * b.cosh(), a.cos() * b.sinh());
            c_div(num, den)?
        }
        "IMSEC" => c_div((1.0, 0.0), (a.cos() * b.cosh(), -a.sin() * b.sinh()))?,
        "IMCSC" => c_div((1.0, 0.0), (a.sin() * b.cosh(), a.cos() * b.sinh()))?,
        "IMSINH" => {
            if !a.sinh().is_finite() || !a.cosh().is_finite() {
                return Err(CalcError::Num);
            }
            (a.sinh() * b.cos(), a.cosh() * b.sin())
        }
        "IMCOSH" => {
            if !a.sinh().is_finite() || !a.cosh().is_finite() {
                return Err(CalcError::Num);
            }
            (a.cosh() * b.cos(), a.sinh() * b.sin())
        }
        "IMTANH" => {
            if !a.sinh().is_finite() || !a.cosh().is_finite() {
                return Err(CalcError::Num);
            }
            if b != 0.0 {
                let den = (2.0 * a).cosh() + (2.0 * b).cos();
                if den == 0.0 || !den.is_finite() {
                    return Err(CalcError::Num);
                }
                ((2.0 * a).sinh() / den, (2.0 * b).sin() / den)
            } else {
                (a.tanh(), 0.0)
            }
        }
        "IMCOTH" => {
            if !a.sinh().is_finite() || !a.cosh().is_finite() {
                return Err(CalcError::Num);
            }
            if b != 0.0 {
                let den = (2.0 * a).cosh() - (2.0 * b).cos();
                if den == 0.0 || !den.is_finite() {
                    return Err(CalcError::Num);
                }
                ((2.0 * a).sinh() / den, -(2.0 * b).sin() / den)
            } else {
                let th = a.tanh();
                if th == 0.0 {
                    return Err(CalcError::Num);
                }
                (1.0 / th, 0.0)
            }
        }
        "IMSECH" => c_div((1.0, 0.0), (a.cosh() * b.cos(), a.sinh() * b.sin()))?,
        "IMCSCH" => c_div((1.0, 0.0), (a.sinh() * b.cos(), a.cosh() * b.sin()))?,
        "IMEXP" => {
            let ea = a.exp();
            (ea * b.cos(), ea * b.sin())
        }
        "IMLN" => {
            let r = a.hypot(b);
            if r == 0.0 {
                return Err(CalcError::Num);
            }
            (r.ln(), b.atan2(a))
        }
        "IMLOG10" => {
            let r = a.hypot(b);
            if r == 0.0 {
                return Err(CalcError::Num);
            }
            let inv = 1.0 / 10.0f64.ln();
            (r.ln() * inv, b.atan2(a) * inv)
        }
        "IMLOG2" => {
            let r = a.hypot(b);
            if r == 0.0 {
                return Err(CalcError::Num);
            }
            let inv = 1.0 / 2.0f64.ln();
            (r.ln() * inv, b.atan2(a) * inv)
        }
        "IMSQRT" => {
            let r = a.hypot(b).sqrt();
            let theta = 0.5 * b.atan2(a);
            (r * theta.cos(), r * theta.sin())
        }
        _ => return Err(CalcError::Name),
    };
    if !re.is_finite() || !im.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(CellValue::Text(format_complex_num(re, im, suffix)))
}

/// Evaluates `IMLOG(inumber, [base])` with default base 10.
pub fn eval_imlog(s: &str, base: f64) -> Result<CellValue, CalcError> {
    let t = s.trim();
    let suffix = if t.ends_with('j') { "j" } else { "i" };
    let (a, b) = parse_complex_str(t)?;
    let r = a.hypot(b);
    if r == 0.0 || !base.is_finite() || base <= 0.0 {
        return Err(CalcError::Num);
    }
    let ln_base = base.ln();
    if ln_base == 0.0 || !ln_base.is_finite() {
        return Err(CalcError::Num);
    }
    let re = r.ln() / ln_base;
    let im = b.atan2(a) / ln_base;
    if !re.is_finite() || !im.is_finite() {
        return Err(CalcError::Num);
    }
    Ok(CellValue::Text(format_complex_num(re, im, suffix)))
}
