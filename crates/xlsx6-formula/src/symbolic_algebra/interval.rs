use super::simplify::is_int_f64;
use super::*;

// ============================================================================
// 5. Outward-Rounded Interval Arithmetic & Static Formula Domain Analyzer
// ============================================================================

/// Returns the smallest `f64` strictly greater than `x` (IEEE-754 bit-exact, safe Rust).
#[inline]
pub fn next_up_f64(x: f64) -> f64 {
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits(1);
    }
    let bits = x.to_bits();
    let next = if x > 0.0 { bits + 1 } else { bits - 1 };
    f64::from_bits(next)
}

/// Returns the largest `f64` strictly less than `x` (IEEE-754 bit-exact, safe Rust).
#[inline]
pub fn next_down_f64(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits((1u64 << 63) | 1);
    }
    let bits = x.to_bits();
    let next = if x > 0.0 { bits - 1 } else { bits + 1 };
    f64::from_bits(next)
}

#[inline]
pub(super) fn widen_down_2ulp(x: f64) -> f64 {
    next_down_f64(next_down_f64(x))
}

#[inline]
pub(super) fn widen_up_2ulp(x: f64) -> f64 {
    next_up_f64(next_up_f64(x))
}

/// Closed real interval `[lo, hi]` with conservative outward-rounded IEEE-754 arithmetic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntervalF64 {
    pub lo: f64,
    pub hi: f64,
}

/// Outcome of dividing two intervals, explicitly distinguishing safe division from
/// boundary/interior zero denominators.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntervalDivOutcome {
    pub bounds: IntervalF64,
    pub definite_div_zero: bool,
    pub possible_div_zero: bool,
}

/// Outcome of a domain-restricted elementary function (`ln`, `sqrt`, `asin`, `acos`, `tan`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntervalDomainOutcome {
    pub bounds: IntervalF64,
    pub definite_violation: bool,
    pub possible_violation: bool,
}

impl IntervalF64 {
    /// Exact degenerate point interval `[x, x]`.
    pub fn point(x: f64) -> Result<Self, CalcError> {
        if x.is_nan() {
            return Err(CalcError::Num);
        }
        let v = if x == 0.0 { 0.0 } else { x };
        Ok(Self { lo: v, hi: v })
    }

    /// Creates a closed interval `[lo, hi]`, enforcing `lo <= hi` and rejecting `NaN`.
    pub fn new(lo: f64, hi: f64) -> Result<Self, CalcError> {
        if lo.is_nan() || hi.is_nan() || lo > hi {
            return Err(CalcError::Num);
        }
        Ok(Self {
            lo: if lo == 0.0 { 0.0 } else { lo },
            hi: if hi == 0.0 { 0.0 } else { hi },
        })
    }

    /// Unbounded interval `[-inf, +inf]`.
    pub const fn entire() -> Self {
        Self {
            lo: f64::NEG_INFINITY,
            hi: f64::INFINITY,
        }
    }

    /// Non-negative ray `[0, +inf]`.
    pub const fn non_negative() -> Self {
        Self {
            lo: 0.0,
            hi: f64::INFINITY,
        }
    }

    #[inline]
    pub fn width(self) -> f64 {
        self.hi - self.lo
    }

    #[inline]
    pub fn midpoint(self) -> f64 {
        if self.lo.is_infinite() || self.hi.is_infinite() {
            0.0
        } else {
            self.lo + 0.5 * (self.hi - self.lo)
        }
    }

    #[inline]
    pub fn contains(self, x: f64) -> bool {
        x >= self.lo && x <= self.hi
    }

    #[inline]
    pub fn contains_zero(self) -> bool {
        self.lo <= 0.0 && self.hi >= 0.0
    }

    #[inline]
    pub fn is_zero_point(self) -> bool {
        self.lo == 0.0 && self.hi == 0.0
    }

    #[inline]
    pub fn strictly_positive(self) -> bool {
        self.lo > 0.0
    }

    #[inline]
    pub fn strictly_negative(self) -> bool {
        self.hi < 0.0
    }

    #[inline]
    pub fn is_bounded(self) -> bool {
        self.lo.is_finite() && self.hi.is_finite()
    }

    /// Convex interval hull containing both `self` and `other`.
    #[inline]
    pub fn hull(self, other: Self) -> Self {
        Self {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    /// Intersection of two intervals, or `None` if disjoint.
    #[inline]
    pub fn intersect(self, other: Self) -> Option<Self> {
        let lo = self.lo.max(other.lo);
        let hi = self.hi.min(other.hi);
        if lo <= hi {
            Some(Self { lo, hi })
        } else {
            None
        }
    }

    /// Outward-rounded negation `-[a, b] = [-b, -a]`.
    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn neg(self) -> Self {
        Self {
            lo: -self.hi,
            hi: -self.lo,
        }
    }

    /// Outward-rounded addition `[a, b] + [c, d]`.
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, rhs: Self) -> Self {
        let lo = if self.lo == f64::NEG_INFINITY || rhs.lo == f64::NEG_INFINITY {
            f64::NEG_INFINITY
        } else {
            next_down_f64(self.lo + rhs.lo)
        };
        let hi = if self.hi == f64::INFINITY || rhs.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            next_up_f64(self.hi + rhs.hi)
        };
        Self { lo, hi }
    }

    /// Outward-rounded subtraction `[a, b] - [c, d]`.
    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, rhs: Self) -> Self {
        self.add(rhs.neg())
    }

    /// Outward-rounded multiplication over all four endpoint products.
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, rhs: Self) -> Self {
        if self.is_zero_point() || rhs.is_zero_point() {
            return Self { lo: 0.0, hi: 0.0 };
        }
        let mul_safe = |x: f64, y: f64| -> f64 {
            if x == 0.0 || y == 0.0 {
                0.0
            } else {
                x * y
            }
        };
        let p1 = mul_safe(self.lo, rhs.lo);
        let p2 = mul_safe(self.lo, rhs.hi);
        let p3 = mul_safe(self.hi, rhs.lo);
        let p4 = mul_safe(self.hi, rhs.hi);
        let raw_lo = p1.min(p2).min(p3).min(p4);
        let raw_hi = p1.max(p2).max(p3).max(p4);
        Self {
            lo: if raw_lo.is_finite() {
                next_down_f64(raw_lo)
            } else {
                raw_lo
            },
            hi: if raw_hi.is_finite() {
                next_up_f64(raw_hi)
            } else {
                raw_hi
            },
        }
    }

    /// Outward-rounded division reporting definite or possible division-by-zero.
    #[allow(clippy::should_implement_trait)]
    pub fn div(self, rhs: Self) -> IntervalDivOutcome {
        if rhs.is_zero_point() {
            return IntervalDivOutcome {
                bounds: Self::entire(),
                definite_div_zero: true,
                possible_div_zero: true,
            };
        }
        if rhs.strictly_positive() || rhs.strictly_negative() {
            // Safe denominator: 1 / [c, d] = [1/d, 1/c] with outward rounding
            let inv_lo = if rhs.hi.is_infinite() {
                0.0
            } else {
                next_down_f64(1.0 / rhs.hi)
            };
            let inv_hi = if rhs.lo.is_infinite() {
                0.0
            } else {
                next_up_f64(1.0 / rhs.lo)
            };
            let recip = Self {
                lo: inv_lo.min(inv_hi),
                hi: inv_lo.max(inv_hi),
            };
            return IntervalDivOutcome {
                bounds: self.mul(recip),
                definite_div_zero: false,
                possible_div_zero: false,
            };
        }
        // Denominator contains 0 (either boundary or interior)
        if rhs.lo == 0.0 {
            // rhs = [0, hi] with hi > 0 -> 1/rhs = [1/hi, +inf]
            let recip = Self {
                lo: next_down_f64(1.0 / rhs.hi),
                hi: f64::INFINITY,
            };
            return IntervalDivOutcome {
                bounds: self.mul(recip),
                definite_div_zero: false,
                possible_div_zero: true,
            };
        }
        if rhs.hi == 0.0 {
            // rhs = [lo, 0] with lo < 0 -> 1/rhs = [-inf, 1/lo]
            let recip = Self {
                lo: f64::NEG_INFINITY,
                hi: next_up_f64(1.0 / rhs.lo),
            };
            return IntervalDivOutcome {
                bounds: self.mul(recip),
                definite_div_zero: false,
                possible_div_zero: true,
            };
        }
        // Zero strictly in interior of denominator
        IntervalDivOutcome {
            bounds: Self::entire(),
            definite_div_zero: false,
            possible_div_zero: true,
        }
    }

    /// Outward-rounded absolute value `|[a, b]|`.
    pub fn abs(self) -> Self {
        if self.lo >= 0.0 {
            self
        } else if self.hi <= 0.0 {
            self.neg()
        } else {
            Self {
                lo: 0.0,
                hi: (-self.lo).max(self.hi),
            }
        }
    }

    /// Outward-rounded integer power `self ^ n` handling even/odd parity tightly.
    pub fn pow_int(self, n: i32) -> IntervalDivOutcome {
        if n == 0 {
            return IntervalDivOutcome {
                bounds: Self { lo: 1.0, hi: 1.0 },
                definite_div_zero: self.is_zero_point(),
                possible_div_zero: self.contains_zero(),
            };
        }
        if n < 0 {
            let pos = self.pow_int(n.saturating_neg());
            let one = Self { lo: 1.0, hi: 1.0 };
            return one.div(pos.bounds);
        }
        let k = n as u32;
        if k % 2 == 1 {
            // Odd power is strictly monotone increasing
            let lo = widen_down_2ulp(self.lo.powi(n));
            let hi = widen_up_2ulp(self.hi.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        } else if self.lo >= 0.0 {
            let lo = widen_down_2ulp(self.lo.powi(n)).max(0.0);
            let hi = widen_up_2ulp(self.hi.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        } else if self.hi <= 0.0 {
            let lo = widen_down_2ulp(self.hi.powi(n)).max(0.0);
            let hi = widen_up_2ulp(self.lo.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        } else {
            let max_abs = (-self.lo).max(self.hi);
            let hi = widen_up_2ulp(max_abs.powi(n));
            IntervalDivOutcome {
                bounds: Self { lo: 0.0, hi },
                definite_div_zero: false,
                possible_div_zero: false,
            }
        }
    }

    /// Outward-rounded exponential `exp([a, b])`.
    pub fn exp(self) -> Self {
        let lo = if self.lo == f64::NEG_INFINITY {
            0.0
        } else {
            widen_down_2ulp(self.lo.exp()).max(0.0)
        };
        let hi = if self.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            widen_up_2ulp(self.hi.exp())
        };
        Self { lo, hi }
    }

    /// Outward-rounded natural logarithm `ln([a, b])` with strict positivity domain check.
    pub fn ln(self) -> IntervalDomainOutcome {
        if self.hi <= 0.0 {
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo <= 0.0;
        let lo = if self.lo <= 0.0 {
            f64::NEG_INFINITY
        } else {
            widen_down_2ulp(self.lo.ln())
        };
        let hi = if self.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            widen_up_2ulp(self.hi.ln())
        };
        IntervalDomainOutcome {
            bounds: Self { lo, hi },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded base-10 logarithm `log10([a, b])`.
    pub fn log10(self) -> IntervalDomainOutcome {
        let ln_out = self.ln();
        if ln_out.definite_violation {
            return ln_out;
        }
        let inv_ln10 = Self {
            lo: next_down_f64(1.0 / LN_10),
            hi: next_up_f64(1.0 / LN_10),
        };
        IntervalDomainOutcome {
            bounds: ln_out.bounds.mul(inv_ln10),
            definite_violation: false,
            possible_violation: ln_out.possible_violation,
        }
    }

    /// Outward-rounded square root `sqrt([a, b])` with non-negativity domain check.
    pub fn sqrt(self) -> IntervalDomainOutcome {
        if self.hi < 0.0 {
            return IntervalDomainOutcome {
                bounds: Self::non_negative(),
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo < 0.0;
        let lo = if self.lo <= 0.0 {
            0.0
        } else {
            widen_down_2ulp(self.lo.sqrt()).max(0.0)
        };
        let hi = if self.hi == f64::INFINITY {
            f64::INFINITY
        } else {
            widen_up_2ulp(self.hi.sqrt())
        };
        IntervalDomainOutcome {
            bounds: Self { lo, hi },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded `sin([a, b])` accounting for exact interior periodic extrema
    /// at `pi/2 + 2*k*pi` (max `+1`) and `-pi/2 + 2*k*pi` (min `-1`).
    pub fn sin(self) -> Self {
        let two_pi = 2.0 * PI;
        if !self.is_bounded() || self.width() >= two_pi {
            return Self { lo: -1.0, hi: 1.0 };
        }
        let s_lo = self.lo.sin();
        let s_hi = self.hi.sin();
        let mut lo = widen_down_2ulp(s_lo.min(s_hi)).max(-1.0);
        let mut hi = widen_up_2ulp(s_lo.max(s_hi)).min(1.0);

        let k_max = ((self.lo - 0.5 * PI) / two_pi).ceil();
        if 0.5 * PI + k_max * two_pi <= self.hi + 1e-13 {
            hi = 1.0;
        }
        let k_min = ((self.lo + 0.5 * PI) / two_pi).ceil();
        if -0.5 * PI + k_min * two_pi <= self.hi + 1e-13 {
            lo = -1.0;
        }
        Self { lo, hi }
    }

    /// Outward-rounded `cos([a, b])` accounting for exact interior periodic extrema
    /// at `2*k*pi` (max `+1`) and `pi + 2*k*pi` (min `-1`).
    pub fn cos(self) -> Self {
        let two_pi = 2.0 * PI;
        if !self.is_bounded() || self.width() >= two_pi {
            return Self { lo: -1.0, hi: 1.0 };
        }
        let c_lo = self.lo.cos();
        let c_hi = self.hi.cos();
        let mut lo = widen_down_2ulp(c_lo.min(c_hi)).max(-1.0);
        let mut hi = widen_up_2ulp(c_lo.max(c_hi)).min(1.0);

        let k_max = (self.lo / two_pi).ceil();
        if k_max * two_pi <= self.hi + 1e-13 {
            hi = 1.0;
        }
        let k_min = ((self.lo - PI) / two_pi).ceil();
        if PI + k_min * two_pi <= self.hi + 1e-13 {
            lo = -1.0;
        }
        Self { lo, hi }
    }

    /// Outward-rounded `tan([a, b])` checking for odd-multiple `pi/2` poles.
    pub fn tan(self) -> IntervalDomainOutcome {
        if !self.is_bounded() || self.width() >= PI {
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: false,
                possible_violation: true,
            };
        }
        // Check whether any pole (k + 0.5) * PI lies in [lo, hi]
        let k_pole = ((self.lo / PI) - 0.5).ceil();
        let pole = (k_pole + 0.5) * PI;
        if pole <= self.hi + 1e-13 {
            let definite = (self.hi - self.lo).abs() <= ZERO_TOL && (self.lo - pole).abs() <= 1e-13;
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: definite,
                possible_violation: true,
            };
        }
        // Strictly increasing on any pole-free interval
        let lo = widen_down_2ulp(self.lo.tan());
        let hi = widen_up_2ulp(self.hi.tan());
        IntervalDomainOutcome {
            bounds: Self { lo, hi },
            definite_violation: false,
            possible_violation: false,
        }
    }

    /// Outward-rounded `asin([a, b])` enforcing `[-1, 1]` domain.
    pub fn asin(self) -> IntervalDomainOutcome {
        if self.hi < -1.0 || self.lo > 1.0 {
            return IntervalDomainOutcome {
                bounds: Self {
                    lo: -0.5 * PI,
                    hi: 0.5 * PI,
                },
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo < -1.0 || self.hi > 1.0;
        let clo = self.lo.clamp(-1.0, 1.0);
        let chi = self.hi.clamp(-1.0, 1.0);
        IntervalDomainOutcome {
            bounds: Self {
                lo: widen_down_2ulp(clo.asin()).max(-0.5 * PI),
                hi: widen_up_2ulp(chi.asin()).min(0.5 * PI),
            },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded `acos([a, b])` enforcing `[-1, 1]` domain (monotone decreasing).
    pub fn acos(self) -> IntervalDomainOutcome {
        if self.hi < -1.0 || self.lo > 1.0 {
            return IntervalDomainOutcome {
                bounds: Self { lo: 0.0, hi: PI },
                definite_violation: true,
                possible_violation: true,
            };
        }
        let possible = self.lo < -1.0 || self.hi > 1.0;
        let clo = self.lo.clamp(-1.0, 1.0);
        let chi = self.hi.clamp(-1.0, 1.0);
        IntervalDomainOutcome {
            bounds: Self {
                lo: widen_down_2ulp(chi.acos()).max(0.0),
                hi: widen_up_2ulp(clo.acos()).min(PI),
            },
            definite_violation: false,
            possible_violation: possible,
        }
    }

    /// Outward-rounded `atan([a, b])` (strictly increasing on `R`).
    pub fn atan(self) -> Self {
        Self {
            lo: widen_down_2ulp(self.lo.atan()).max(-0.5 * PI),
            hi: widen_up_2ulp(self.hi.atan()).min(0.5 * PI),
        }
    }

    /// Outward-rounded `sinh([a, b])` (strictly increasing).
    pub fn sinh(self) -> Self {
        Self {
            lo: widen_down_2ulp(self.lo.sinh()),
            hi: widen_up_2ulp(self.hi.sinh()),
        }
    }

    /// Outward-rounded `cosh([a, b])` (minimum `1.0` at `0`).
    pub fn cosh(self) -> Self {
        if self.lo >= 0.0 {
            Self {
                lo: widen_down_2ulp(self.lo.cosh()).max(1.0),
                hi: widen_up_2ulp(self.hi.cosh()),
            }
        } else if self.hi <= 0.0 {
            Self {
                lo: widen_down_2ulp(self.hi.cosh()).max(1.0),
                hi: widen_up_2ulp(self.lo.cosh()),
            }
        } else {
            let max_abs = (-self.lo).max(self.hi);
            Self {
                lo: 1.0,
                hi: widen_up_2ulp(max_abs.cosh()),
            }
        }
    }

    /// Outward-rounded `tanh([a, b])` (strictly increasing in `[-1, 1]`).
    pub fn tanh(self) -> Self {
        Self {
            lo: widen_down_2ulp(self.lo.tanh()).max(-1.0),
            hi: widen_up_2ulp(self.hi.tanh()).min(1.0),
        }
    }

    /// General outward-rounded interval exponentiation `self ^ exp`.
    pub fn pow_interval(self, exp: Self) -> IntervalDomainOutcome {
        // Exact point integer exponent fast path
        if (exp.hi - exp.lo).abs() <= ZERO_TOL && is_int_f64(exp.lo) {
            let n = exp.lo.round() as i32;
            let out = self.pow_int(n);
            return IntervalDomainOutcome {
                bounds: out.bounds,
                definite_violation: out.definite_div_zero,
                possible_violation: out.possible_div_zero,
            };
        }
        // General real power: x^y = exp(y * ln(x)) requires x > 0 (or x >= 0 if y > 0)
        if self.hi < 0.0 {
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: true,
                possible_violation: true,
            };
        }
        if self.is_zero_point() {
            if exp.strictly_positive() {
                return IntervalDomainOutcome {
                    bounds: Self { lo: 0.0, hi: 0.0 },
                    definite_violation: false,
                    possible_violation: false,
                };
            }
            return IntervalDomainOutcome {
                bounds: Self::entire(),
                definite_violation: exp.hi <= 0.0,
                possible_violation: true,
            };
        }
        let possible_neg = self.lo < 0.0 || (self.lo == 0.0 && exp.lo <= 0.0);
        let ln_x = self.ln();
        let prod = exp.mul(ln_x.bounds);
        let mut bounds = prod.exp();
        if self.lo == 0.0 && exp.strictly_positive() {
            bounds.lo = 0.0;
        }
        IntervalDomainOutcome {
            bounds,
            definite_violation: false,
            possible_violation: possible_neg,
        }
    }
}
