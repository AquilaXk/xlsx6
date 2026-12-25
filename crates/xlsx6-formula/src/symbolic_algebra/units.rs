use super::simplify::is_int_f64;
use super::*;

// ============================================================================
// 6. SI Dimensional / Unit Consistency Checker for Engineering Formulas
// ============================================================================

/// 7-component SI base unit dimension vector `[m, kg, s, A, K, mol, cd]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct UnitDim {
    /// Length (meter, `m`)
    pub m: i16,
    /// Mass (kilogram, `kg`)
    pub kg: i16,
    /// Time (second, `s`)
    pub s: i16,
    /// Electric current (ampere, `A`)
    pub a: i16,
    /// Thermodynamic temperature (kelvin, `K`)
    pub k: i16,
    /// Amount of substance (mole, `mol`)
    pub mol: i16,
    /// Luminous intensity (candela, `cd`)
    pub cd: i16,
}

impl UnitDim {
    pub const DIMENSIONLESS: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const METER: Self = Self {
        m: 1,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const KILOGRAM: Self = Self {
        m: 0,
        kg: 1,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const SECOND: Self = Self {
        m: 0,
        kg: 0,
        s: 1,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const AMPERE: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const KELVIN: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 1,
        mol: 0,
        cd: 0,
    };
    pub const MOLE: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 1,
        cd: 0,
    };
    pub const CANDELA: Self = Self {
        m: 0,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 1,
    };

    // Common SI derived engineering dimensions
    pub const AREA: Self = Self {
        m: 2,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const VOLUME: Self = Self {
        m: 3,
        kg: 0,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const VELOCITY: Self = Self {
        m: 1,
        kg: 0,
        s: -1,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const ACCELERATION: Self = Self {
        m: 1,
        kg: 0,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const DENSITY: Self = Self {
        m: -3,
        kg: 1,
        s: 0,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const HERTZ: Self = Self {
        m: 0,
        kg: 0,
        s: -1,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const NEWTON: Self = Self {
        m: 1,
        kg: 1,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const PASCAL: Self = Self {
        m: -1,
        kg: 1,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const JOULE: Self = Self {
        m: 2,
        kg: 1,
        s: -2,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const WATT: Self = Self {
        m: 2,
        kg: 1,
        s: -3,
        a: 0,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const COULOMB: Self = Self {
        m: 0,
        kg: 0,
        s: 1,
        a: 1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const VOLT: Self = Self {
        m: 2,
        kg: 1,
        s: -3,
        a: -1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const FARAD: Self = Self {
        m: -2,
        kg: -1,
        s: 4,
        a: 2,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const OHM: Self = Self {
        m: 2,
        kg: 1,
        s: -3,
        a: -2,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const SIEMENS: Self = Self {
        m: -2,
        kg: -1,
        s: 3,
        a: 2,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const WEBER: Self = Self {
        m: 2,
        kg: 1,
        s: -2,
        a: -1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const TESLA: Self = Self {
        m: 0,
        kg: 1,
        s: -2,
        a: -1,
        k: 0,
        mol: 0,
        cd: 0,
    };
    pub const HENRY: Self = Self {
        m: 2,
        kg: 1,
        s: -2,
        a: -2,
        k: 0,
        mol: 0,
        cd: 0,
    };

    #[inline]
    pub const fn is_dimensionless(self) -> bool {
        self.m == 0
            && self.kg == 0
            && self.s == 0
            && self.a == 0
            && self.k == 0
            && self.mol == 0
            && self.cd == 0
    }

    #[inline]
    pub const fn mul(self, rhs: Self) -> Self {
        Self {
            m: self.m + rhs.m,
            kg: self.kg + rhs.kg,
            s: self.s + rhs.s,
            a: self.a + rhs.a,
            k: self.k + rhs.k,
            mol: self.mol + rhs.mol,
            cd: self.cd + rhs.cd,
        }
    }

    #[inline]
    pub const fn div(self, rhs: Self) -> Self {
        Self {
            m: self.m - rhs.m,
            kg: self.kg - rhs.kg,
            s: self.s - rhs.s,
            a: self.a - rhs.a,
            k: self.k - rhs.k,
            mol: self.mol - rhs.mol,
            cd: self.cd - rhs.cd,
        }
    }

    #[inline]
    pub const fn pow_i16(self, exp: i16) -> Self {
        Self {
            m: self.m.saturating_mul(exp),
            kg: self.kg.saturating_mul(exp),
            s: self.s.saturating_mul(exp),
            a: self.a.saturating_mul(exp),
            k: self.k.saturating_mul(exp),
            mol: self.mol.saturating_mul(exp),
            cd: self.cd.saturating_mul(exp),
        }
    }

    /// Takes an exact integer `root`-th root (`root > 0`), returning `None` if any exponent
    /// is not evenly divisible by `root`.
    pub const fn root_i16(self, root: i16) -> Option<Self> {
        if root <= 0 {
            return None;
        }
        if self.m % root != 0
            || self.kg % root != 0
            || self.s % root != 0
            || self.a % root != 0
            || self.k % root != 0
            || self.mol % root != 0
            || self.cd % root != 0
        {
            return None;
        }
        Some(Self {
            m: self.m / root,
            kg: self.kg / root,
            s: self.s / root,
            a: self.a / root,
            k: self.k / root,
            mol: self.mol / root,
            cd: self.cd / root,
        })
    }

    /// Parses a compound unit string like `"m/s^2"`, `"kg*m^2/s^2"`, `"kW"`, `"MPa"`, `"N*m"`
    /// and returns its SI dimension (discarding the numeric scale factor).
    pub fn from_symbol(spec: &str) -> Result<Self, CalcError> {
        parse_unit_with_scale(spec).map(|(dim, _)| dim)
    }

    /// Formats the dimension in canonical SI base-unit notation (recognizing common named units).
    pub fn format_si(self) -> String {
        if self.is_dimensionless() {
            return "1".to_owned();
        }
        let named = match self {
            Self::NEWTON => Some("N"),
            Self::PASCAL => Some("Pa"),
            Self::JOULE => Some("J"),
            Self::WATT => Some("W"),
            Self::HERTZ => Some("Hz"),
            Self::VOLT => Some("V"),
            Self::OHM => Some("Ohm"),
            Self::COULOMB => Some("C"),
            Self::FARAD => Some("F"),
            Self::TESLA => Some("T"),
            Self::WEBER => Some("Wb"),
            Self::HENRY => Some("H"),
            _ => None,
        };
        if let Some(sym) = named {
            return sym.to_owned();
        }
        let parts = [
            ("kg", self.kg),
            ("m", self.m),
            ("s", self.s),
            ("A", self.a),
            ("K", self.k),
            ("mol", self.mol),
            ("cd", self.cd),
        ];
        let mut num = Vec::new();
        let mut den = Vec::new();
        for (sym, exp) in parts {
            if exp == 1 {
                num.push(sym.to_owned());
            } else if exp > 1 {
                num.push(format!("{}^{}", sym, exp));
            } else if exp == -1 {
                den.push(sym.to_owned());
            } else if exp < -1 {
                den.push(format!("{}^{}", sym, -exp));
            }
        }
        let num_str = if num.is_empty() {
            "1".to_owned()
        } else {
            num.join("*")
        };
        if den.is_empty() {
            num_str
        } else {
            format!("{}/{}", num_str, den.join("*"))
        }
    }
}

/// Looks up a single atomic unit token (e.g. `"m"`, `"km"`, `"MPa"`, `"kWh"`, `"ft"`, `"psi"`)
/// returning `(si_dimension, factor_to_si_base)`.
pub(super) fn lookup_atomic_unit(token: &str) -> Option<(UnitDim, f64)> {
    match token {
        "1" | "" | "rad" | "sr" => Some((UnitDim::DIMENSIONLESS, 1.0)),
        "deg" => Some((UnitDim::DIMENSIONLESS, PI / 180.0)),
        "%" => Some((UnitDim::DIMENSIONLESS, 0.01)),
        // Length
        "nm" => Some((UnitDim::METER, 1e-9)),
        "um" => Some((UnitDim::METER, 1e-6)),
        "mm" => Some((UnitDim::METER, 1e-3)),
        "cm" => Some((UnitDim::METER, 1e-2)),
        "m" => Some((UnitDim::METER, 1.0)),
        "km" => Some((UnitDim::METER, 1e3)),
        "in" => Some((UnitDim::METER, 0.0254)),
        "ft" => Some((UnitDim::METER, 0.3048)),
        "yd" => Some((UnitDim::METER, 0.9144)),
        "mi" => Some((UnitDim::METER, 1609.344)),
        // Mass
        "mg" => Some((UnitDim::KILOGRAM, 1e-6)),
        "g" => Some((UnitDim::KILOGRAM, 1e-3)),
        "kg" => Some((UnitDim::KILOGRAM, 1.0)),
        "t" | "tonne" => Some((UnitDim::KILOGRAM, 1e3)),
        "lb" | "lbm" => Some((UnitDim::KILOGRAM, 0.453_592_37)),
        // Time
        "ns" => Some((UnitDim::SECOND, 1e-9)),
        "us" => Some((UnitDim::SECOND, 1e-6)),
        "ms" => Some((UnitDim::SECOND, 1e-3)),
        "s" | "sec" => Some((UnitDim::SECOND, 1.0)),
        "min" => Some((UnitDim::SECOND, 60.0)),
        "h" | "hr" => Some((UnitDim::SECOND, 3600.0)),
        "day" => Some((UnitDim::SECOND, 86400.0)),
        // Electrical & thermal
        "mA" => Some((UnitDim::AMPERE, 1e-3)),
        "A" => Some((UnitDim::AMPERE, 1.0)),
        "K" => Some((UnitDim::KELVIN, 1.0)),
        "mol" => Some((UnitDim::MOLE, 1.0)),
        "cd" => Some((UnitDim::CANDELA, 1.0)),
        // Frequency
        "Hz" => Some((UnitDim::HERTZ, 1.0)),
        "kHz" => Some((UnitDim::HERTZ, 1e3)),
        "MHz" => Some((UnitDim::HERTZ, 1e6)),
        "GHz" => Some((UnitDim::HERTZ, 1e9)),
        // Force
        "N" => Some((UnitDim::NEWTON, 1.0)),
        "kN" => Some((UnitDim::NEWTON, 1e3)),
        "MN" => Some((UnitDim::NEWTON, 1e6)),
        "lbf" => Some((UnitDim::NEWTON, 4.448_221_615_260_5)),
        // Pressure
        "Pa" => Some((UnitDim::PASCAL, 1.0)),
        "kPa" => Some((UnitDim::PASCAL, 1e3)),
        "MPa" => Some((UnitDim::PASCAL, 1e6)),
        "GPa" => Some((UnitDim::PASCAL, 1e9)),
        "bar" => Some((UnitDim::PASCAL, 1e5)),
        "atm" => Some((UnitDim::PASCAL, 101_325.0)),
        "psi" => Some((UnitDim::PASCAL, 6_894.757_293_168)),
        // Energy
        "J" => Some((UnitDim::JOULE, 1.0)),
        "kJ" => Some((UnitDim::JOULE, 1e3)),
        "MJ" => Some((UnitDim::JOULE, 1e6)),
        "Wh" => Some((UnitDim::JOULE, 3_600.0)),
        "kWh" => Some((UnitDim::JOULE, 3_600_000.0)),
        "cal" => Some((UnitDim::JOULE, 4.184)),
        "kcal" => Some((UnitDim::JOULE, 4_184.0)),
        // Power
        "mW" => Some((UnitDim::WATT, 1e-3)),
        "W" => Some((UnitDim::WATT, 1.0)),
        "kW" => Some((UnitDim::WATT, 1e3)),
        "MW" => Some((UnitDim::WATT, 1e6)),
        "hp" => Some((UnitDim::WATT, 745.699_871_582_270_2)),
        // Electromagnetism
        "C" => Some((UnitDim::COULOMB, 1.0)),
        "mV" => Some((UnitDim::VOLT, 1e-3)),
        "V" => Some((UnitDim::VOLT, 1.0)),
        "kV" => Some((UnitDim::VOLT, 1e3)),
        "uF" => Some((UnitDim::FARAD, 1e-6)),
        "F" => Some((UnitDim::FARAD, 1.0)),
        "Ohm" => Some((UnitDim::OHM, 1.0)),
        "kOhm" => Some((UnitDim::OHM, 1e3)),
        "MOhm" => Some((UnitDim::OHM, 1e6)),
        "S" => Some((UnitDim::SIEMENS, 1.0)),
        "Wb" => Some((UnitDim::WEBER, 1.0)),
        "T" => Some((UnitDim::TESLA, 1.0)),
        "H" => Some((UnitDim::HENRY, 1.0)),
        // Volume
        "L" => Some((UnitDim::VOLUME, 1e-3)),
        "mL" => Some((UnitDim::VOLUME, 1e-6)),
        _ => None,
    }
}

/// Parses a compound engineering unit expression such as `"kg*m^2/s^2"`, `"km/h"`, `"N*m"`,
/// or `"W/m^2"` into `(UnitDim, scale_factor_to_si_base)`.
pub fn parse_unit_with_scale(spec: &str) -> Result<(UnitDim, f64), CalcError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok((UnitDim::DIMENSIONLESS, 1.0));
    }
    let mut dim = UnitDim::DIMENSIONLESS;
    let mut scale = 1.0f64;
    let mut in_denom = false;

    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'*' {
            i += 1;
            continue;
        }
        if bytes[i] == b'/' {
            in_denom = true;
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'*'
            && bytes[i] != b'/'
            && bytes[i] != b'^'
        {
            i += 1;
        }
        let token = &trimmed[start..i];
        let (atom_dim, atom_scale) = lookup_atomic_unit(token).ok_or(CalcError::Value)?;

        let mut exp: i16 = 1;
        if i < bytes.len() && bytes[i] == b'^' {
            i += 1;
            let exp_start = i;
            if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            exp = trimmed[exp_start..i]
                .parse::<i16>()
                .map_err(|_| CalcError::Value)?;
        }
        let signed_exp = if in_denom { -exp } else { exp };
        dim = dim.mul(atom_dim.pow_i16(signed_exp));
        scale *= atom_scale.powi(signed_exp as i32);
    }

    Ok((dim, scale))
}

/// Converts a scalar quantity `value` from `from_unit` to `to_unit`, failing with
/// `CalcError::Value` if the two units are dimensionally incompatible.
pub fn convert_value_between_units(
    value: f64,
    from_unit: &str,
    to_unit: &str,
) -> Result<f64, CalcError> {
    if !value.is_finite() {
        return Err(CalcError::Num);
    }
    let (d_from, s_from) = parse_unit_with_scale(from_unit)?;
    let (d_to, s_to) = parse_unit_with_scale(to_unit)?;
    if d_from != d_to {
        return Err(CalcError::Value);
    }
    Ok(value * (s_from / s_to))
}

/// Categories of dimensional/unit inconsistencies detected in an engineering formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitConflictKind {
    AdditionMismatch,
    ComparisonMismatch,
    NonDimensionlessTranscendentalArg,
    NonDimensionlessExponent,
    NonConstantExponentWithUnits,
    FractionalUnitRoot,
    BranchUnitMismatch,
    RangeUnitMismatch,
    UnknownCellUnit,
    IncompatibleFunctionArgs,
}

/// Diagnostic item emitted by the dimensional consistency checker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitDiagnostic {
    pub kind: UnitConflictKind,
    pub message: String,
    pub expected: Option<UnitDim>,
    pub actual: Option<UnitDim>,
}

/// Result of dimensional inference over a formula `Expr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitInferenceReport {
    pub inferred: Option<UnitDim>,
    pub diagnostics: Vec<UnitDiagnostic>,
    pub is_consistent: bool,
}

/// Infers the SI dimension of `expr` given known cell dimensions in `cell_units`,
/// reporting all dimensional homogeneity violations (e.g., adding meters to seconds,
/// passing dimensioned values to `SIN`/`EXP`/`LN`, or taking `SQRT` of odd-exponent units).
pub fn infer_expr_unit(
    expr: &Expr,
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
) -> UnitInferenceReport {
    let mut diagnostics = Vec::new();
    let inferred = infer_unit_rec(expr, cell_units, &mut diagnostics, 0);
    let is_consistent = diagnostics.is_empty() && inferred.is_some();
    UnitInferenceReport {
        inferred,
        diagnostics,
        is_consistent,
    }
}

pub(super) fn infer_unit_rec(
    expr: &Expr,
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
    diags: &mut Vec<UnitDiagnostic>,
    depth: usize,
) -> Option<UnitDim> {
    if depth > MAX_SYMBOLIC_DEPTH {
        return None;
    }
    match expr {
        Expr::Number(_) | Expr::Bool(_) => Some(UnitDim::DIMENSIONLESS),
        Expr::Cell(q, a) => {
            let key = CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            };
            if let Some(&dim) = cell_units.get(&key) {
                Some(dim)
            } else {
                diags.push(UnitDiagnostic {
                    kind: UnitConflictKind::UnknownCellUnit,
                    message: format!("cell {} has no assigned SI unit", key.format_a1()),
                    expected: None,
                    actual: None,
                });
                None
            }
        }
        Expr::Paren(e)
        | Expr::UnaryPlus(e)
        | Expr::UnaryNeg(e)
        | Expr::Percent(e)
        | Expr::ImplicitIntersect(e) => infer_unit_rec(e, cell_units, diags, depth + 1),
        Expr::Binary(op, l, r) => {
            let dl = infer_unit_rec(l, cell_units, diags, depth + 1);
            let dr = infer_unit_rec(r, cell_units, diags, depth + 1);
            match op {
                BinOp::Add | BinOp::Sub => match (dl, dr) {
                    (Some(a), Some(b)) => {
                        if a == b {
                            Some(a)
                        } else {
                            diags.push(UnitDiagnostic {
                                kind: UnitConflictKind::AdditionMismatch,
                                message: format!(
                                    "cannot add/subtract incompatible units '{}' and '{}'",
                                    a.format_si(),
                                    b.format_si()
                                ),
                                expected: Some(a),
                                actual: Some(b),
                            });
                            None
                        }
                    }
                    _ => None,
                },
                BinOp::Mul => match (dl, dr) {
                    (Some(a), Some(b)) => Some(a.mul(b)),
                    _ => None,
                },
                BinOp::Div => match (dl, dr) {
                    (Some(a), Some(b)) => Some(a.div(b)),
                    _ => None,
                },
                BinOp::Pow => infer_power_unit(dl, dr, r, diags),
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if let (Some(a), Some(b)) = (dl, dr) {
                        if a != b {
                            diags.push(UnitDiagnostic {
                                kind: UnitConflictKind::ComparisonMismatch,
                                message: format!(
                                    "cannot compare incompatible units '{}' and '{}'",
                                    a.format_si(),
                                    b.format_si()
                                ),
                                expected: Some(a),
                                actual: Some(b),
                            });
                        }
                    }
                    Some(UnitDim::DIMENSIONLESS)
                }
                BinOp::Concat => Some(UnitDim::DIMENSIONLESS),
            }
        }
        Expr::Call(name, args) => infer_call_unit(name, args, cell_units, diags, depth + 1),
        _ => None,
    }
}

/// Evaluates a constant rational/float exponent expression (no cell refs) for `base ^ exp`.
pub(super) fn eval_const_exponent(exp_expr: &Expr) -> Option<f64> {
    let empty = BTreeMap::new();
    if !collect_referenced_cells(exp_expr).is_empty() {
        return None;
    }
    eval_numeric_expr(exp_expr, &empty).ok()
}

pub(super) fn infer_power_unit(
    base_dim: Option<UnitDim>,
    exp_dim: Option<UnitDim>,
    exp_expr: &Expr,
    diags: &mut Vec<UnitDiagnostic>,
) -> Option<UnitDim> {
    if let Some(ed) = exp_dim {
        if !ed.is_dimensionless() {
            diags.push(UnitDiagnostic {
                kind: UnitConflictKind::NonDimensionlessExponent,
                message: format!("exponent must be dimensionless, got '{}'", ed.format_si()),
                expected: Some(UnitDim::DIMENSIONLESS),
                actual: Some(ed),
            });
            return None;
        }
    }
    let bd = base_dim?;
    if bd.is_dimensionless() {
        return Some(UnitDim::DIMENSIONLESS);
    }
    let Some(exp_val) = eval_const_exponent(exp_expr) else {
        diags.push(UnitDiagnostic {
            kind: UnitConflictKind::NonConstantExponentWithUnits,
            message: format!(
                "dimensioned base '{}' raised to non-constant exponent",
                bd.format_si()
            ),
            expected: None,
            actual: Some(bd),
        });
        return None;
    };
    if is_int_f64(exp_val) && exp_val.abs() <= 100.0 {
        return Some(bd.pow_i16(exp_val.round() as i16));
    }
    // Check small rational exponents p/q with q in 2..=6 (e.g., 0.5 = 1/2, 1.5 = 3/2, 1/3)
    for q in 2..=6i16 {
        let p_f = exp_val * (q as f64);
        if is_int_f64(p_f) && p_f.abs() <= 100.0 {
            let p = p_f.round() as i16;
            let raised = bd.pow_i16(p);
            if let Some(rooted) = raised.root_i16(q) {
                return Some(rooted);
            }
        }
    }
    diags.push(UnitDiagnostic {
        kind: UnitConflictKind::FractionalUnitRoot,
        message: format!(
            "cannot raise unit '{}' to fractional power {}",
            bd.format_si(),
            exp_val
        ),
        expected: None,
        actual: Some(bd),
    });
    None
}

pub(super) fn collect_arg_units(
    args: &[Expr],
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
    diags: &mut Vec<UnitDiagnostic>,
    depth: usize,
) -> Vec<Option<UnitDim>> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(q, a1, a2) => {
                if let Ok(keys) = expand_range_keys(q, a1, a2) {
                    for k in keys {
                        if let Some(&dim) = cell_units.get(&k) {
                            out.push(Some(dim));
                        } else {
                            diags.push(UnitDiagnostic {
                                kind: UnitConflictKind::UnknownCellUnit,
                                message: format!(
                                    "cell {} in range has no assigned SI unit",
                                    k.format_a1()
                                ),
                                expected: None,
                                actual: None,
                            });
                            out.push(None);
                        }
                    }
                }
            }
            Expr::Omitted => {}
            other => out.push(infer_unit_rec(other, cell_units, diags, depth + 1)),
        }
    }
    out
}

pub(super) fn infer_call_unit(
    name: &str,
    args: &[Expr],
    cell_units: &BTreeMap<CellRefKey, UnitDim>,
    diags: &mut Vec<UnitDiagnostic>,
    depth: usize,
) -> Option<UnitDim> {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "PI" => Some(UnitDim::DIMENSIONLESS),
        "ABS" if args.len() == 1 => infer_unit_rec(&args[0], cell_units, diags, depth),
        "SIGN" if args.len() == 1 => {
            let _ = infer_unit_rec(&args[0], cell_units, diags, depth);
            Some(UnitDim::DIMENSIONLESS)
        }
        "SQRT" if args.len() == 1 => {
            let d = infer_unit_rec(&args[0], cell_units, diags, depth)?;
            match d.root_i16(2) {
                Some(rooted) => Some(rooted),
                None => {
                    diags.push(UnitDiagnostic {
                        kind: UnitConflictKind::FractionalUnitRoot,
                        message: format!(
                            "SQRT requires even SI exponents, got '{}'",
                            d.format_si()
                        ),
                        expected: None,
                        actual: Some(d),
                    });
                    None
                }
            }
        }
        "POWER" if args.len() == 2 => {
            let bd = infer_unit_rec(&args[0], cell_units, diags, depth);
            let ed = infer_unit_rec(&args[1], cell_units, diags, depth);
            infer_power_unit(bd, ed, &args[1], diags)
        }
        "EXP" | "LN" | "LOG" | "LOG10" | "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN"
        | "SINH" | "COSH" | "TANH" => {
            for arg in args {
                if let Some(d) = infer_unit_rec(arg, cell_units, diags, depth) {
                    if !d.is_dimensionless() {
                        diags.push(UnitDiagnostic {
                            kind: UnitConflictKind::NonDimensionlessTranscendentalArg,
                            message: format!(
                                "{} requires dimensionless argument, got '{}'",
                                up,
                                d.format_si()
                            ),
                            expected: Some(UnitDim::DIMENSIONLESS),
                            actual: Some(d),
                        });
                    }
                }
            }
            Some(UnitDim::DIMENSIONLESS)
        }
        "ATAN2" if args.len() == 2 => {
            let dx = infer_unit_rec(&args[0], cell_units, diags, depth);
            let dy = infer_unit_rec(&args[1], cell_units, diags, depth);
            if let (Some(a), Some(b)) = (dx, dy) {
                if a != b {
                    diags.push(UnitDiagnostic {
                        kind: UnitConflictKind::IncompatibleFunctionArgs,
                        message: format!(
                            "ATAN2 operands must share the same unit, got '{}' and '{}'",
                            a.format_si(),
                            b.format_si()
                        ),
                        expected: Some(a),
                        actual: Some(b),
                    });
                }
            }
            Some(UnitDim::DIMENSIONLESS)
        }
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" => {
            let dims = collect_arg_units(args, cell_units, diags, depth);
            let mut expected: Option<UnitDim> = None;
            let mut mismatch = false;
            for d_opt in dims {
                let Some(d) = d_opt else {
                    mismatch = true;
                    continue;
                };
                match expected {
                    None => expected = Some(d),
                    Some(exp) if exp != d => {
                        diags.push(UnitDiagnostic {
                            kind: UnitConflictKind::RangeUnitMismatch,
                            message: format!(
                                "{} received mixed units '{}' and '{}'",
                                up,
                                exp.format_si(),
                                d.format_si()
                            ),
                            expected: Some(exp),
                            actual: Some(d),
                        });
                        mismatch = true;
                    }
                    _ => {}
                }
            }
            if mismatch {
                None
            } else {
                expected
            }
        }
        "PRODUCT" => {
            let dims = collect_arg_units(args, cell_units, diags, depth);
            let mut acc = UnitDim::DIMENSIONLESS;
            for d_opt in dims {
                acc = acc.mul(d_opt?);
            }
            Some(acc)
        }
        "IF" if args.len() == 2 || args.len() == 3 => {
            let _ = infer_unit_rec(&args[0], cell_units, diags, depth);
            let dt = infer_unit_rec(&args[1], cell_units, diags, depth);
            let df = if args.len() == 3 {
                infer_unit_rec(&args[2], cell_units, diags, depth)
            } else {
                Some(UnitDim::DIMENSIONLESS)
            };
            match (dt, df) {
                (Some(a), Some(b)) => {
                    if a == b {
                        Some(a)
                    } else {
                        diags.push(UnitDiagnostic {
                            kind: UnitConflictKind::BranchUnitMismatch,
                            message: format!(
                                "IF branches return incompatible units '{}' and '{}'",
                                a.format_si(),
                                b.format_si()
                            ),
                            expected: Some(a),
                            actual: Some(b),
                        });
                        None
                    }
                }
                _ => None,
            }
        }
        _ => {
            diags.push(UnitDiagnostic {
                kind: UnitConflictKind::IncompatibleFunctionArgs,
                message: format!("unknown unit rule for function {}", up),
                expected: None,
                actual: None,
            });
            None
        }
    }
}

// ============================================================================
// 7. Unit Tests
// ============================================================================
