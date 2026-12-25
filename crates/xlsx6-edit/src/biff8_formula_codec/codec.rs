#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

use std::fmt::Write;

use xlsx6_formula::{parse_formula, BinOp, Expr, SheetQual};
use xlsx6_grid::AnchorAddr;

use super::{
    biff8_error_byte_to_literal, calc_error_to_biff8_byte, decode_biff8_short_string,
    encode_biff8_short_string, lookup_biff8_function_by_index, lookup_biff8_function_by_name,
    read_f64, read_u16, Biff8AreaRef, Biff8CellRef, Biff8FormulaContext, Biff8FormulaError,
    Biff8Ptg, PtgClass, MAX_BIFF8_RGCE_BYTES, MAX_BIFF8_STACK_DEPTH,
};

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
