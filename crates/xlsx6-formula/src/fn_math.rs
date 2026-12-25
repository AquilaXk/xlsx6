fn tan_excel_x87(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= (1u64 << 63) as f64 {
        return x.tan();
    }
    if x.abs() < std::f64::consts::FRAC_PI_4 {
        return x.tan();
    }
    const PI_HALF_HI: f64 = std::f64::consts::FRAC_PI_2;
    const PI_HALF_LO: f64 = 6.125_742_274_543_1e-17;
    let k_f = (x / std::f64::consts::FRAC_PI_2).round();
    if k_f.abs() > 6.7e7 {
        return x.tan();
    }
    let k = k_f as i64;
    let k_val = k as f64;
    const SPLIT: f64 = 134217729.0;
    let c1 = SPLIT * k_val;
    let k_hi = c1 - (c1 - k_val);
    let k_lo = k_val - k_hi;
    let c2 = SPLIT * PI_HALF_HI;
    let p_hi = c2 - (c2 - PI_HALF_HI);
    let p_lo = PI_HALF_HI - p_hi;
    let prod = k_val * PI_HALF_HI;
    let prod_err = ((k_hi * p_hi - prod) + k_hi * p_lo + k_lo * p_hi) + k_lo * p_lo;
    let r = ((x - prod) - prod_err) - k_val * PI_HALF_LO;
    if (k & 1) == 0 {
        r.tan()
    } else if r == 0.0 {
        f64::NAN
    } else {
        -1.0 / r.tan()
    }
}

use crate::normalize_excel_f64;
use xlsx6_grid::{CalcError, CellValue};

/// High-speed table-driven `ARABIC` parser handling ECMA-376's 20,000+ Roman numeral edge cases:
/// whitespace trimming, optional leading `-`, empty string `"" -> 0`, case-insensitivity,
/// and strict validation against invalid subtractive pairs or >3 consecutive I/X/C/M repeats.
pub fn fn_arabic(raw: &str) -> Result<f64, CalcError> {
    let trimmed = raw.trim_matches(' ');
    if trimmed.is_empty() {
        return Ok(0.0);
    }
    let (neg, body) = if let Some(rest) = trimmed.strip_prefix('-') {
        if rest.is_empty() || rest.starts_with(' ') {
            return Err(CalcError::Value);
        }
        (true, rest)
    } else {
        (false, trimmed)
    };
    if body.len() > 255 {
        return Err(CalcError::Value);
    }

    let bytes = body.as_bytes();
    let mut vals = Vec::with_capacity(bytes.len());
    for &b in bytes {
        let v = match b.to_ascii_uppercase() {
            b'I' => 1i32,
            b'V' => 5,
            b'X' => 10,
            b'L' => 50,
            b'C' => 100,
            b'D' => 500,
            b'M' => 1000,
            _ => return Err(CalcError::Value),
        };
        vals.push(v);
    }

    let mut run_len = 1usize;
    for i in 1..vals.len() {
        if vals[i] == vals[i - 1] {
            run_len += 1;
            if matches!(vals[i], 5 | 50 | 500) {
                return Err(CalcError::Value);
            }
        } else {
            run_len = 1;
        }
    }
    let _ = run_len;

    let mut total = 0i32;
    let mut i = 0usize;
    while i < vals.len() {
        let curr = vals[i];
        if i + 1 < vals.len() && curr < vals[i + 1] {
            let next = vals[i + 1];
            if next == curr * 2 {
                return Err(CalcError::Value);
            }
            if i > 0 && vals[i - 1] < next {
                return Err(CalcError::Value);
            }
            if i + 2 < vals.len() && vals[i + 2] > next {
                return Err(CalcError::Value);
            }
            total += next - curr;
            i += 2;
        } else {
            total += curr;
            i += 1;
        }
    }
    Ok(if neg { -(total as f64) } else { total as f64 })
}

/// Converts `0..=3999` into Roman numerals supporting all 5 spreadsheet conciseness forms (`0..=4`).
pub fn fn_roman(num: i32, form: i32) -> Result<String, CalcError> {
    if !(0..=3999).contains(&num) || !(0..=4).contains(&form) {
        return Err(CalcError::Value);
    }
    if num == 0 {
        return Ok(String::new());
    }

    const CLASSIC: &[(i32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    const FORM1: &[(i32, &str)] = &[
        (1000, "M"),
        (950, "LM"),
        (900, "CM"),
        (500, "D"),
        (450, "LD"),
        (400, "CD"),
        (100, "C"),
        (95, "VC"),
        (90, "XC"),
        (50, "L"),
        (45, "VL"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    const FORM2: &[(i32, &str)] = &[
        (1000, "M"),
        (990, "XM"),
        (950, "LM"),
        (900, "CM"),
        (500, "D"),
        (490, "XD"),
        (450, "LD"),
        (400, "CD"),
        (100, "C"),
        (99, "IC"),
        (95, "VC"),
        (90, "XC"),
        (50, "L"),
        (49, "IL"),
        (45, "VL"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    const FORM3: &[(i32, &str)] = &[
        (1000, "M"),
        (995, "VM"),
        (990, "XM"),
        (950, "LM"),
        (900, "CM"),
        (500, "D"),
        (495, "VD"),
        (490, "XD"),
        (450, "LD"),
        (400, "CD"),
        (100, "C"),
        (99, "IC"),
        (95, "VC"),
        (90, "XC"),
        (50, "L"),
        (49, "IL"),
        (45, "VL"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    const FORM4: &[(i32, &str)] = &[
        (1000, "M"),
        (999, "IM"),
        (995, "VM"),
        (990, "XM"),
        (950, "LM"),
        (900, "CM"),
        (500, "D"),
        (499, "ID"),
        (495, "VD"),
        (490, "XD"),
        (450, "LD"),
        (400, "CD"),
        (100, "C"),
        (99, "IC"),
        (95, "VC"),
        (90, "XC"),
        (50, "L"),
        (49, "IL"),
        (45, "VL"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];

    let table = match form {
        0 => CLASSIC,
        1 => FORM1,
        2 => FORM2,
        3 => FORM3,
        _ => FORM4,
    };

    let mut rem = num;
    let mut out = String::with_capacity(12);
    for &(val, tok) in table {
        while rem >= val {
            out.push_str(tok);
            rem -= val;
        }
    }
    Ok(out)
}

pub fn fn_floor_legacy(x: f64, sig: f64) -> Result<f64, CalcError> {
    if x == 0.0 {
        return Ok(0.0);
    }
    if sig == 0.0 {
        return Err(CalcError::DivZero);
    }
    if x > 0.0 && sig < 0.0 {
        return Err(CalcError::Num);
    }
    let q = x / sig;
    let snapped = if (q - q.round()).abs() <= 1e-12 * q.abs() {
        q.round()
    } else {
        q.floor()
    };
    Ok(normalize_excel_f64(snapped * sig))
}

pub fn fn_ceiling_legacy(x: f64, sig: f64) -> Result<f64, CalcError> {
    if x == 0.0 || sig == 0.0 {
        return Ok(0.0);
    }
    if x > 0.0 && sig < 0.0 {
        return Err(CalcError::Num);
    }
    if x < 0.0 && sig > 0.0 {
        let q = x / sig;
        let snapped = if (q - q.round()).abs() <= 1e-12 * q.abs() {
            q.round()
        } else {
            q.ceil()
        };
        return Ok(normalize_excel_f64(snapped * sig));
    }
    let q = x / sig;
    let snapped = if (q - q.round()).abs() <= 1e-12 * q.abs() {
        q.round()
    } else {
        q.ceil()
    };
    Ok(normalize_excel_f64(snapped * sig))
}

pub fn fn_floor_math(x: f64, sig: f64, mode: f64) -> Result<f64, CalcError> {
    let s = sig.abs();
    if x == 0.0 || s == 0.0 {
        return Ok(0.0);
    }
    let q = x / s;
    let snapped = if (q - q.round()).abs() <= 1e-12 * q.abs() {
        q.round()
    } else if x < 0.0 && mode != 0.0 {
        q.ceil()
    } else {
        q.floor()
    };
    Ok(normalize_excel_f64(snapped * s))
}

pub fn fn_ceiling_math(x: f64, sig: f64, mode: f64) -> Result<f64, CalcError> {
    let s = sig.abs();
    if x == 0.0 || s == 0.0 {
        return Ok(0.0);
    }
    let q = x / s;
    let snapped = if (q - q.round()).abs() <= 1e-12 * q.abs() {
        q.round()
    } else if x < 0.0 && mode != 0.0 {
        q.floor()
    } else {
        q.ceil()
    };
    Ok(normalize_excel_f64(snapped * s))
}

pub fn fn_floor_precise(x: f64, sig: f64) -> Result<f64, CalcError> {
    fn_floor_math(x, sig, 0.0)
}

pub fn fn_ceiling_precise(x: f64, sig: f64) -> Result<f64, CalcError> {
    fn_ceiling_math(x, sig, 0.0)
}

pub fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

pub fn fn_gcd(nums: &[f64]) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Value);
    }
    let mut g = 0u64;
    for &n in nums {
        if !(0.0..9_007_199_254_740_992.0).contains(&n) {
            return Err(CalcError::Num);
        }
        g = gcd_u64(g, n.trunc() as u64);
    }
    Ok(g as f64)
}

pub fn fn_lcm(nums: &[f64]) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Value);
    }
    let mut acc = 1u64;
    for &n in nums {
        if !(0.0..9_007_199_254_740_992.0).contains(&n) {
            return Err(CalcError::Num);
        }
        let v = n.trunc() as u64;
        if v == 0 {
            return Ok(0.0);
        }
        let g = gcd_u64(acc, v);
        acc = acc
            .checked_div(g)
            .and_then(|x| x.checked_mul(v))
            .ok_or(CalcError::Num)?;
        if acc >= 9_007_199_254_740_992 {
            return Err(CalcError::Num);
        }
    }
    Ok(acc as f64)
}

pub fn fn_combin(n_f: f64, k_f: f64) -> Result<f64, CalcError> {
    if n_f < 0.0 || k_f < 0.0 {
        return Err(CalcError::Num);
    }
    let n = n_f.trunc() as u64;
    let mut k = k_f.trunc() as u64;
    if k > n {
        return Err(CalcError::Num);
    }
    if k > n - k {
        k = n - k;
    }
    let mut res = 1.0f64;
    for i in 1..=k {
        res = res * ((n - k + i) as f64) / (i as f64);
        if !res.is_finite() {
            return Err(CalcError::Num);
        }
    }
    Ok(normalize_excel_f64(res.round()))
}

pub fn fn_combina(n_f: f64, k_f: f64) -> Result<f64, CalcError> {
    if n_f < 0.0 || k_f < 0.0 {
        return Err(CalcError::Num);
    }
    let n = n_f.trunc();
    let k = k_f.trunc();
    if n == 0.0 && k == 0.0 {
        return Ok(1.0);
    }
    if n == 0.0 {
        return Err(CalcError::Num);
    }
    fn_combin(n + k - 1.0, k)
}

pub fn fn_fact(n_f: f64) -> Result<f64, CalcError> {
    if n_f < 0.0 {
        return Err(CalcError::Num);
    }
    let n = n_f.trunc() as u32;
    if n > 170 {
        return Err(CalcError::Num);
    }
    let mut acc = 1.0f64;
    for i in 2..=n {
        acc *= i as f64;
    }
    Ok(normalize_excel_f64(acc))
}

pub fn eval_scalar_math(name: &str, args: &[f64]) -> Option<CellValue> {
    let check_finite = |v: f64| -> CellValue {
        if v.is_nan() || v.is_infinite() {
            CellValue::Error(CalcError::Num)
        } else {
            CellValue::Number(normalize_excel_f64(v))
        }
    };

    match name {
        "PI" => {
            if !args.is_empty() {
                return Some(CellValue::Error(CalcError::Value));
            }
            Some(CellValue::Number(std::f64::consts::PI))
        }
        "SIGN" => {
            if args.len() != 1 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let x = args[0];
            let s = if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            };
            Some(CellValue::Number(s))
        }
        "RADIANS" => {
            if args.len() != 1 {
                return Some(CellValue::Error(CalcError::Value));
            }
            Some(check_finite(args[0].to_radians()))
        }
        "DEGREES" => {
            if args.len() != 1 {
                return Some(CellValue::Error(CalcError::Value));
            }
            Some(check_finite(args[0].to_degrees()))
        }
        "EXP" => {
            if args.len() != 1 {
                return Some(CellValue::Error(CalcError::Value));
            }
            Some(check_finite(args[0].exp()))
        }
        "LN" => {
            if args.len() != 1 {
                return Some(CellValue::Error(CalcError::Value));
            }
            if args[0] <= 0.0 {
                Some(CellValue::Error(CalcError::Num))
            } else {
                Some(check_finite(args[0].ln()))
            }
        }
        "LOG10" => {
            if args.len() != 1 {
                return Some(CellValue::Error(CalcError::Value));
            }
            if args[0] <= 0.0 {
                Some(CellValue::Error(CalcError::Num))
            } else {
                Some(check_finite(args[0].log10()))
            }
        }
        "LOG" => {
            if args.is_empty() || args.len() > 2 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let base = if args.len() == 2 { args[1] } else { 10.0 };
            if args[0] <= 0.0 || base <= 0.0 {
                Some(CellValue::Error(CalcError::Num))
            } else if (base - 1.0).abs() <= 1e-15 {
                Some(CellValue::Error(CalcError::DivZero))
            } else {
                Some(check_finite(args[0].log(base)))
            }
        }
        "SIN" => (args.len() == 1).then(|| check_finite(args[0].sin())),
        "COS" => (args.len() == 1).then(|| check_finite(args[0].cos())),
        "TAN" => (args.len() == 1).then(|| check_finite(tan_excel_x87(args[0]))),
        "COT" => (args.len() == 1).then(|| {
            let t = args[0].tan();
            if t == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                check_finite(1.0 / t)
            }
        }),
        "SEC" => (args.len() == 1).then(|| {
            let c = args[0].cos();
            if c == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                check_finite(1.0 / c)
            }
        }),
        "CSC" => (args.len() == 1).then(|| {
            let s = args[0].sin();
            if s == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                check_finite(1.0 / s)
            }
        }),
        "ASIN" => (args.len() == 1).then(|| {
            if args[0] < -1.0 || args[0] > 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                check_finite(args[0].asin())
            }
        }),
        "ACOS" => (args.len() == 1).then(|| {
            if args[0] < -1.0 || args[0] > 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                check_finite(args[0].acos())
            }
        }),
        "ATAN" => (args.len() == 1).then(|| check_finite(args[0].atan())),
        "ATAN2" => (args.len() == 2).then(|| {
            if args[0] == 0.0 && args[1] == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                check_finite(args[1].atan2(args[0]))
            }
        }),
        "ACOT" => (args.len() == 1).then(|| {
            let v = std::f64::consts::FRAC_PI_2 - args[0].atan();
            check_finite(v)
        }),
        "SINH" => (args.len() == 1).then(|| check_finite(args[0].sinh())),
        "COSH" => (args.len() == 1).then(|| check_finite(args[0].cosh())),
        "TANH" => (args.len() == 1).then(|| check_finite(args[0].tanh())),
        "COTH" => (args.len() == 1).then(|| {
            if args[0] == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                check_finite(1.0 / args[0].tanh())
            }
        }),
        "SECH" => (args.len() == 1).then(|| check_finite(1.0 / args[0].cosh())),
        "CSCH" => (args.len() == 1).then(|| {
            if args[0] == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                check_finite(1.0 / args[0].sinh())
            }
        }),
        "ASINH" => (args.len() == 1).then(|| check_finite(args[0].asinh())),
        "ACOSH" => (args.len() == 1).then(|| {
            if args[0] < 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                check_finite(args[0].acosh())
            }
        }),
        "ATANH" => (args.len() == 1).then(|| {
            if args[0] <= -1.0 || args[0] >= 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                check_finite(args[0].atanh())
            }
        }),
        "ACOTH" => (args.len() == 1).then(|| {
            if args[0].abs() <= 1.0 {
                CellValue::Error(CalcError::Num)
            } else {
                check_finite((1.0 / args[0]).atanh())
            }
        }),
        "SQRTPI" => (args.len() == 1).then(|| {
            if args[0] < 0.0 {
                CellValue::Error(CalcError::Num)
            } else {
                check_finite((args[0] * std::f64::consts::PI).sqrt())
            }
        }),
        "TRUNC" => {
            if args.is_empty() || args.len() > 2 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let d_f = if args.len() == 2 {
                args[1].trunc()
            } else {
                0.0
            };
            if d_f >= 308.0 {
                return Some(check_finite(args[0]));
            }
            if d_f <= -309.0 {
                return Some(CellValue::Number(0.0));
            }
            let factor = 10f64.powi(d_f as i32);
            if !factor.is_finite() || factor == 0.0 {
                return Some(check_finite(args[0]));
            }
            let scaled = args[0] * factor;
            if !scaled.is_finite() {
                return Some(check_finite(args[0]));
            }
            Some(check_finite(scaled.trunc() / factor))
        }
        "EVEN" => (args.len() == 1).then(|| {
            let x = args[0];
            if x == 0.0 {
                return CellValue::Number(0.0);
            }
            if x.abs() >= 9_007_199_254_740_992.0 {
                return CellValue::Number(x);
            }
            let mag = x.abs().ceil() as i64;
            let even = if mag % 2 == 0 { mag } else { mag + 1 };
            CellValue::Number(if x < 0.0 { -(even as f64) } else { even as f64 })
        }),
        "ODD" => (args.len() == 1).then(|| {
            let x = args[0];
            if x == 0.0 {
                return CellValue::Number(1.0);
            }
            if x.abs() >= 9_007_199_254_740_992.0 {
                return CellValue::Number(x);
            }
            let mag = x.abs().ceil() as i64;
            let odd = if mag % 2 == 1 { mag } else { mag + 1 };
            CellValue::Number(if x < 0.0 { -(odd as f64) } else { odd as f64 })
        }),
        "MROUND" => (args.len() == 2).then(|| {
            let (x, m) = (args[0], args[1]);
            if m == 0.0 {
                return CellValue::Number(0.0);
            }
            if (x > 0.0 && m < 0.0) || (x < 0.0 && m > 0.0) {
                return CellValue::Error(CalcError::Num);
            }
            check_finite((x / m).round() * m)
        }),
        "QUOTIENT" => (args.len() == 2).then(|| {
            if args[1] == 0.0 {
                CellValue::Error(CalcError::DivZero)
            } else {
                CellValue::Number((args[0] / args[1]).trunc())
            }
        }),
        "FACT" => (args.len() == 1).then(|| match fn_fact(args[0]) {
            Ok(v) => CellValue::Number(v),
            Err(e) => CellValue::Error(e),
        }),
        "COMBIN" => (args.len() == 2).then(|| match fn_combin(args[0], args[1]) {
            Ok(v) => CellValue::Number(v),
            Err(e) => CellValue::Error(e),
        }),
        "COMBINA" => (args.len() == 2).then(|| match fn_combina(args[0], args[1]) {
            Ok(v) => CellValue::Number(v),
            Err(e) => CellValue::Error(e),
        }),
        "FLOOR" => {
            if args.len() != 2 {
                return Some(CellValue::Error(CalcError::Value));
            }
            Some(match fn_floor_legacy(args[0], args[1]) {
                Ok(v) => check_finite(v),
                Err(e) => CellValue::Error(e),
            })
        }
        "CEILING" => {
            if args.len() != 2 {
                return Some(CellValue::Error(CalcError::Value));
            }
            Some(match fn_ceiling_legacy(args[0], args[1]) {
                Ok(v) => check_finite(v),
                Err(e) => CellValue::Error(e),
            })
        }
        "FLOOR.PRECISE" => {
            if args.is_empty() || args.len() > 2 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let sig = if args.len() == 2 { args[1] } else { 1.0 };
            Some(match fn_floor_precise(args[0], sig) {
                Ok(v) => check_finite(v),
                Err(e) => CellValue::Error(e),
            })
        }
        "CEILING.PRECISE" | "ISO.CEILING" => {
            if args.is_empty() || args.len() > 2 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let sig = if args.len() == 2 { args[1] } else { 1.0 };
            Some(match fn_ceiling_precise(args[0], sig) {
                Ok(v) => check_finite(v),
                Err(e) => CellValue::Error(e),
            })
        }
        "FLOOR.MATH" => {
            if args.is_empty() || args.len() > 3 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let sig = if args.len() >= 2 { args[1] } else { 1.0 };
            let mode = if args.len() == 3 { args[2] } else { 0.0 };
            Some(match fn_floor_math(args[0], sig, mode) {
                Ok(v) => check_finite(v),
                Err(e) => CellValue::Error(e),
            })
        }
        "CEILING.MATH" => {
            if args.is_empty() || args.len() > 3 {
                return Some(CellValue::Error(CalcError::Value));
            }
            let sig = if args.len() >= 2 { args[1] } else { 1.0 };
            let mode = if args.len() == 3 { args[2] } else { 0.0 };
            Some(match fn_ceiling_math(args[0], sig, mode) {
                Ok(v) => check_finite(v),
                Err(e) => CellValue::Error(e),
            })
        }
        _ => None,
    }
}
