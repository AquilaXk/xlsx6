use super::interval::*;
use super::*;

/// Static domain/safety issue categories detected by interval evaluation over an `Expr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainIssueKind {
    DefiniteDivByZero,
    PossibleDivByZero,
    DefiniteNegativeSqrt,
    PossibleNegativeSqrt,
    DefiniteNonPositiveLog,
    PossibleNonPositiveLog,
    DefiniteInverseTrigOutOfRange,
    PossibleInverseTrigOutOfRange,
    DefinitePowerDomainError,
    PossiblePowerDomainError,
    PossibleTanPole,
    UnboundedOverflow,
    MissingCellBound,
    UnsupportedConstruct,
}

/// A single domain/range warning emitted during static interval analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct DomainWarning {
    pub kind: DomainIssueKind,
    pub context: String,
    pub offending_interval: IntervalF64,
}

/// Complete report from static interval evaluation of a formula expression.
#[derive(Debug, Clone, PartialEq)]
pub struct IntervalEvalReport {
    pub bounds: IntervalF64,
    pub warnings: Vec<DomainWarning>,
    pub definite_error: Option<CalcError>,
    pub visited_cells: BTreeSet<CellRefKey>,
}

impl IntervalEvalReport {
    /// Returns `true` if no division-by-zero, domain violation, or overflow was flagged.
    pub fn is_guaranteed_safe(&self) -> bool {
        self.definite_error.is_none() && self.warnings.is_empty() && self.bounds.is_bounded()
    }

    /// Returns `true` if any definite or possible division-by-zero was detected.
    pub fn has_div_by_zero_risk(&self) -> bool {
        self.warnings.iter().any(|w| {
            matches!(
                w.kind,
                DomainIssueKind::DefiniteDivByZero | DomainIssueKind::PossibleDivByZero
            )
        })
    }
}

/// Statically analyzes the output range, domain validity, and division-by-zero safety of
/// `expr` given conservative interval bounds for referenced cells.
pub fn evaluate_expr_interval(
    expr: &Expr,
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
) -> IntervalEvalReport {
    let mut warnings = Vec::new();
    let mut definite_error = None;
    let mut visited = BTreeSet::new();
    let bounds = eval_interval_rec(
        expr,
        cell_bounds,
        &mut warnings,
        &mut definite_error,
        &mut visited,
        0,
    );
    if !bounds.is_bounded() && definite_error.is_none() {
        warnings.push(DomainWarning {
            kind: DomainIssueKind::UnboundedOverflow,
            context: "expression output interval is unbounded".to_owned(),
            offending_interval: bounds,
        });
    }
    IntervalEvalReport {
        bounds,
        warnings,
        definite_error,
        visited_cells: visited,
    }
}

pub(super) fn eval_interval_rec(
    expr: &Expr,
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
    visited: &mut BTreeSet<CellRefKey>,
    depth: usize,
) -> IntervalF64 {
    if depth > MAX_SYMBOLIC_DEPTH {
        warnings.push(DomainWarning {
            kind: DomainIssueKind::UnsupportedConstruct,
            context: "AST depth limit exceeded".to_owned(),
            offending_interval: IntervalF64::entire(),
        });
        return IntervalF64::entire();
    }
    match expr {
        Expr::Number(n) => IntervalF64::point(*n).unwrap_or_else(|_| IntervalF64::entire()),
        Expr::Bool(b) => IntervalF64 {
            lo: if *b { 1.0 } else { 0.0 },
            hi: if *b { 1.0 } else { 0.0 },
        },
        Expr::ErrorLit(e) => {
            if definite_error.is_none() {
                *definite_error = Some(*e);
            }
            IntervalF64::entire()
        }
        Expr::Cell(q, a) => {
            let key = CellRefKey {
                sheet: q.clone(),
                addr: a.addr,
            };
            visited.insert(key.clone());
            if let Some(&iv) = cell_bounds.get(&key) {
                iv
            } else {
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::MissingCellBound,
                    context: format!("no interval bound provided for {}", key.format_a1()),
                    offending_interval: IntervalF64::entire(),
                });
                IntervalF64::entire()
            }
        }
        Expr::Paren(e) | Expr::UnaryPlus(e) | Expr::ImplicitIntersect(e) => {
            eval_interval_rec(e, cell_bounds, warnings, definite_error, visited, depth + 1)
        }
        Expr::UnaryNeg(e) => {
            eval_interval_rec(e, cell_bounds, warnings, definite_error, visited, depth + 1).neg()
        }
        Expr::Percent(e) => {
            let iv =
                eval_interval_rec(e, cell_bounds, warnings, definite_error, visited, depth + 1);
            let scale = IntervalF64 {
                lo: next_down_f64(0.01),
                hi: next_up_f64(0.01),
            };
            iv.mul(scale)
        }
        Expr::Binary(op, l, r) => {
            let lv =
                eval_interval_rec(l, cell_bounds, warnings, definite_error, visited, depth + 1);
            let rv =
                eval_interval_rec(r, cell_bounds, warnings, definite_error, visited, depth + 1);
            match op {
                BinOp::Add => lv.add(rv),
                BinOp::Sub => lv.sub(rv),
                BinOp::Mul => lv.mul(rv),
                BinOp::Div => {
                    let out = lv.div(rv);
                    if out.definite_div_zero {
                        if definite_error.is_none() {
                            *definite_error = Some(CalcError::DivZero);
                        }
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::DefiniteDivByZero,
                            context: "denominator interval is identically zero".to_owned(),
                            offending_interval: rv,
                        });
                    } else if out.possible_div_zero {
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::PossibleDivByZero,
                            context: "denominator interval contains zero".to_owned(),
                            offending_interval: rv,
                        });
                    }
                    out.bounds
                }
                BinOp::Pow => {
                    let out = lv.pow_interval(rv);
                    if out.definite_violation {
                        if definite_error.is_none() {
                            *definite_error = Some(CalcError::Num);
                        }
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::DefinitePowerDomainError,
                            context: "invalid base/exponent domain in power".to_owned(),
                            offending_interval: lv,
                        });
                    } else if out.possible_violation {
                        warnings.push(DomainWarning {
                            kind: DomainIssueKind::PossiblePowerDomainError,
                            context: "power base/exponent interval may hit invalid domain"
                                .to_owned(),
                            offending_interval: lv,
                        });
                    }
                    out.bounds
                }
                BinOp::Lt => eval_cmp_interval(lv.hi < rv.lo, lv.lo >= rv.hi),
                BinOp::Le => eval_cmp_interval(lv.hi <= rv.lo, lv.lo > rv.hi),
                BinOp::Gt => eval_cmp_interval(lv.lo > rv.hi, lv.hi <= rv.lo),
                BinOp::Ge => eval_cmp_interval(lv.lo >= rv.hi, lv.hi < rv.lo),
                BinOp::Eq => eval_cmp_interval(
                    lv.lo == lv.hi && rv.lo == rv.hi && (lv.lo - rv.lo).abs() <= ZERO_TOL,
                    lv.intersect(rv).is_none(),
                ),
                BinOp::Ne => eval_cmp_interval(
                    lv.intersect(rv).is_none(),
                    lv.lo == lv.hi && rv.lo == rv.hi && (lv.lo - rv.lo).abs() <= ZERO_TOL,
                ),
                BinOp::Concat => IntervalF64::entire(),
            }
        }
        Expr::Call(name, args) => eval_interval_call(
            name,
            args,
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth + 1,
        ),
        _ => {
            warnings.push(DomainWarning {
                kind: DomainIssueKind::UnsupportedConstruct,
                context: "unsupported AST node in interval evaluator".to_owned(),
                offending_interval: IntervalF64::entire(),
            });
            IntervalF64::entire()
        }
    }
}

#[inline]
pub(super) fn eval_cmp_interval(always_true: bool, always_false: bool) -> IntervalF64 {
    if always_true {
        IntervalF64 { lo: 1.0, hi: 1.0 }
    } else if always_false {
        IntervalF64 { lo: 0.0, hi: 0.0 }
    } else {
        IntervalF64 { lo: 0.0, hi: 1.0 }
    }
}

pub(super) fn collect_interval_args(
    args: &[Expr],
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
    visited: &mut BTreeSet<CellRefKey>,
    depth: usize,
) -> Vec<IntervalF64> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(q, a1, a2) => {
                if let Ok(keys) = expand_range_keys(q, a1, a2) {
                    for k in keys {
                        visited.insert(k.clone());
                        if let Some(&iv) = cell_bounds.get(&k) {
                            out.push(iv);
                        } else {
                            warnings.push(DomainWarning {
                                kind: DomainIssueKind::MissingCellBound,
                                context: format!(
                                    "no interval bound provided for {}",
                                    k.format_a1()
                                ),
                                offending_interval: IntervalF64::entire(),
                            });
                            out.push(IntervalF64::entire());
                        }
                    }
                }
            }
            Expr::Omitted => {}
            other => out.push(eval_interval_rec(
                other,
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth + 1,
            )),
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_interval_call(
    name: &str,
    args: &[Expr],
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
    visited: &mut BTreeSet<CellRefKey>,
    depth: usize,
) -> IntervalF64 {
    let up = name.to_ascii_uppercase();
    match up.as_str() {
        "PI" => IntervalF64 {
            lo: next_down_f64(PI),
            hi: next_up_f64(PI),
        },
        "EXP" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .exp(),
        "LN" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.ln();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LN argument must be strictly positive",
                warnings,
                definite_error,
            )
        }
        "LOG10" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.log10();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG10 argument must be strictly positive",
                warnings,
                definite_error,
            )
        }
        "LOG" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.log10();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG argument must be strictly positive",
                warnings,
                definite_error,
            )
        }
        "LOG" if args.len() == 2 => {
            let x = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let b = eval_interval_rec(
                &args[1],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let lx = record_domain_outcome(
                x.ln(),
                x,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG argument must be strictly positive",
                warnings,
                definite_error,
            );
            let lb = record_domain_outcome(
                b.ln(),
                b,
                DomainIssueKind::DefiniteNonPositiveLog,
                DomainIssueKind::PossibleNonPositiveLog,
                "LOG base must be strictly positive",
                warnings,
                definite_error,
            );
            let div = lx.div(lb);
            if div.definite_div_zero {
                if definite_error.is_none() {
                    *definite_error = Some(CalcError::DivZero);
                }
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::DefiniteDivByZero,
                    context: "LOG base is 1 (ln(base) == 0)".to_owned(),
                    offending_interval: b,
                });
            } else if div.possible_div_zero {
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::PossibleDivByZero,
                    context: "LOG base interval contains 1".to_owned(),
                    offending_interval: b,
                });
            }
            div.bounds
        }
        "SQRT" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.sqrt();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteNegativeSqrt,
                DomainIssueKind::PossibleNegativeSqrt,
                "SQRT argument must be non-negative",
                warnings,
                definite_error,
            )
        }
        "ABS" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .abs(),
        "SIN" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .sin(),
        "COS" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .cos(),
        "TAN" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.tan();
            if out.possible_violation {
                warnings.push(DomainWarning {
                    kind: DomainIssueKind::PossibleTanPole,
                    context: "TAN argument interval spans odd multiple of pi/2".to_owned(),
                    offending_interval: v,
                });
            }
            out.bounds
        }
        "ASIN" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.asin();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteInverseTrigOutOfRange,
                DomainIssueKind::PossibleInverseTrigOutOfRange,
                "ASIN argument must lie in [-1, 1]",
                warnings,
                definite_error,
            )
        }
        "ACOS" if args.len() == 1 => {
            let v = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = v.acos();
            record_domain_outcome(
                out,
                v,
                DomainIssueKind::DefiniteInverseTrigOutOfRange,
                DomainIssueKind::PossibleInverseTrigOutOfRange,
                "ACOS argument must lie in [-1, 1]",
                warnings,
                definite_error,
            )
        }
        "ATAN" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .atan(),
        "SINH" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .sinh(),
        "COSH" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .cosh(),
        "TANH" if args.len() == 1 => eval_interval_rec(
            &args[0],
            cell_bounds,
            warnings,
            definite_error,
            visited,
            depth,
        )
        .tanh(),
        "POWER" if args.len() == 2 => {
            let b = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let e = eval_interval_rec(
                &args[1],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let out = b.pow_interval(e);
            record_domain_outcome(
                out,
                b,
                DomainIssueKind::DefinitePowerDomainError,
                DomainIssueKind::PossiblePowerDomainError,
                "POWER base/exponent domain violation",
                warnings,
                definite_error,
            )
        }
        "SUM" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            let mut acc = IntervalF64 { lo: 0.0, hi: 0.0 };
            for iv in items {
                acc = acc.add(iv);
            }
            acc
        }
        "AVERAGE" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            if items.is_empty() {
                if definite_error.is_none() {
                    *definite_error = Some(CalcError::DivZero);
                }
                return IntervalF64::entire();
            }
            let n = items.len() as f64;
            let mut acc = IntervalF64 { lo: 0.0, hi: 0.0 };
            for iv in items {
                acc = acc.add(iv);
            }
            acc.div(IntervalF64 { lo: n, hi: n }).bounds
        }
        "PRODUCT" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            if items.is_empty() {
                return IntervalF64 { lo: 0.0, hi: 0.0 };
            }
            let mut acc = IntervalF64 { lo: 1.0, hi: 1.0 };
            for iv in items {
                acc = acc.mul(iv);
            }
            acc
        }
        "MIN" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            let mut iter = items.into_iter();
            let Some(first) = iter.next() else {
                return IntervalF64 { lo: 0.0, hi: 0.0 };
            };
            let mut lo = first.lo;
            let mut hi = first.hi;
            for iv in iter {
                lo = lo.min(iv.lo);
                hi = hi.min(iv.hi);
            }
            IntervalF64 { lo, hi }
        }
        "MAX" => {
            let items =
                collect_interval_args(args, cell_bounds, warnings, definite_error, visited, depth);
            let mut iter = items.into_iter();
            let Some(first) = iter.next() else {
                return IntervalF64 { lo: 0.0, hi: 0.0 };
            };
            let mut lo = first.lo;
            let mut hi = first.hi;
            for iv in iter {
                lo = lo.max(iv.lo);
                hi = hi.max(iv.hi);
            }
            IntervalF64 { lo, hi }
        }
        "IF" if args.len() == 2 || args.len() == 3 => {
            let cond = eval_interval_rec(
                &args[0],
                cell_bounds,
                warnings,
                definite_error,
                visited,
                depth,
            );
            let definitely_true = cond.strictly_positive() || cond.strictly_negative();
            let definitely_false = cond.is_zero_point();
            if definitely_true {
                eval_interval_rec(
                    &args[1],
                    cell_bounds,
                    warnings,
                    definite_error,
                    visited,
                    depth,
                )
            } else if definitely_false {
                if args.len() == 3 {
                    eval_interval_rec(
                        &args[2],
                        cell_bounds,
                        warnings,
                        definite_error,
                        visited,
                        depth,
                    )
                } else {
                    IntervalF64 { lo: 0.0, hi: 0.0 }
                }
            } else {
                let t_iv = eval_interval_rec(
                    &args[1],
                    cell_bounds,
                    warnings,
                    definite_error,
                    visited,
                    depth,
                );
                let f_iv = if args.len() == 3 {
                    eval_interval_rec(
                        &args[2],
                        cell_bounds,
                        warnings,
                        definite_error,
                        visited,
                        depth,
                    )
                } else {
                    IntervalF64 { lo: 0.0, hi: 0.0 }
                };
                t_iv.hull(f_iv)
            }
        }
        _ => {
            warnings.push(DomainWarning {
                kind: DomainIssueKind::UnsupportedConstruct,
                context: format!("unsupported function {} in interval analyzer", up),
                offending_interval: IntervalF64::entire(),
            });
            IntervalF64::entire()
        }
    }
}

pub(super) fn record_domain_outcome(
    out: IntervalDomainOutcome,
    offending: IntervalF64,
    definite_kind: DomainIssueKind,
    possible_kind: DomainIssueKind,
    msg: &str,
    warnings: &mut Vec<DomainWarning>,
    definite_error: &mut Option<CalcError>,
) -> IntervalF64 {
    if out.definite_violation {
        if definite_error.is_none() {
            *definite_error = Some(CalcError::Num);
        }
        warnings.push(DomainWarning {
            kind: definite_kind,
            context: msg.to_owned(),
            offending_interval: offending,
        });
    } else if out.possible_violation {
        warnings.push(DomainWarning {
            kind: possible_kind,
            context: msg.to_owned(),
            offending_interval: offending,
        });
    }
    out.bounds
}

/// Tightens interval bounds on expressions with repeated variables (mitigating the interval
/// dependency problem, e.g. `A1 * (1 - A1)`) by subdividing bounded variable intervals into
/// sub-boxes and taking the hull of sub-box evaluations (capped at 512 sub-boxes).
pub fn refine_interval_subdivision(
    expr: &Expr,
    cell_bounds: &BTreeMap<CellRefKey, IntervalF64>,
    subdivisions_per_var: usize,
) -> IntervalEvalReport {
    let base_report = evaluate_expr_interval(expr, cell_bounds);
    let k = subdivisions_per_var.max(1);
    if k == 1 || base_report.visited_cells.is_empty() {
        return base_report;
    }

    let splittable: Vec<(CellRefKey, IntervalF64)> = base_report
        .visited_cells
        .iter()
        .filter_map(|key| {
            let iv = *cell_bounds.get(key)?;
            if iv.is_bounded() && iv.width() > 0.0 {
                Some((key.clone(), iv))
            } else {
                None
            }
        })
        .collect();

    if splittable.is_empty() {
        return base_report;
    }

    // Cap total sub-box count at 512 to guarantee bounded execution time
    let mut counts = vec![1usize; splittable.len()];
    let mut total_boxes = 1usize;
    for slot in &mut counts {
        let mut c = k;
        while c > 1 && total_boxes.saturating_mul(c) > 512 {
            c -= 1;
        }
        *slot = c;
        total_boxes = total_boxes.saturating_mul(c);
    }
    if total_boxes <= 1 {
        return base_report;
    }

    let mut hull: Option<IntervalF64> = None;
    let mut all_warnings: Vec<DomainWarning> = Vec::new();
    let mut any_definite_err: Option<CalcError> = None;
    let mut sub_map = cell_bounds.clone();

    for box_idx in 0..total_boxes {
        let mut rem = box_idx;
        for (dim, (key, iv)) in splittable.iter().enumerate() {
            let c = counts[dim];
            let slice_i = rem % c;
            rem /= c;
            let step = iv.width() / (c as f64);
            let sub_lo = if slice_i == 0 {
                iv.lo
            } else {
                next_down_f64(iv.lo + (slice_i as f64) * step).max(iv.lo)
            };
            let sub_hi = if slice_i + 1 == c {
                iv.hi
            } else {
                next_up_f64(iv.lo + ((slice_i + 1) as f64) * step).min(iv.hi)
            };
            sub_map.insert(
                key.clone(),
                IntervalF64 {
                    lo: sub_lo,
                    hi: sub_hi.max(sub_lo),
                },
            );
        }
        let rep = evaluate_expr_interval(expr, &sub_map);
        hull = Some(match hull {
            None => rep.bounds,
            Some(prev) => prev.hull(rep.bounds),
        });
        if any_definite_err.is_none() {
            any_definite_err = rep.definite_error;
        }
        for w in rep.warnings {
            if !all_warnings
                .iter()
                .any(|e| e.kind == w.kind && e.context == w.context)
            {
                all_warnings.push(w);
            }
        }
    }

    IntervalEvalReport {
        bounds: hull.unwrap_or(base_report.bounds),
        warnings: all_warnings,
        definite_error: any_definite_err,
        visited_cells: base_report.visited_cells,
    }
}
