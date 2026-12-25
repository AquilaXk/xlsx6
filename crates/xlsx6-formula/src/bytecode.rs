//! Bit-packed 64-bit formula bytecode compiler, stack VM, and 64-bit dirty-mask wave propagator.
//!
//! Layout of each `PackedOp(u64)`:
//! - bits `[63..56]`: 8-bit `Opcode`
//! - bits `[55..48]`: 8-bit operand/arity flags
//! - bits `[47..32]`: 16-bit auxiliary operand (e.g., column index, arg count, sheet id)
//! - bits `[31..0]`:  32-bit primary payload (constant-pool index, jump target, row index)
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, zero external dependencies.

use std::collections::{BTreeMap, HashMap};

use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, PackedCoord, SheetId, EXCEL_MAX_COLS, EXCEL_MAX_ROWS,
};

use crate::ast::{BinOp, Expr, SheetQual};
use crate::optimizer::{QueryPlanContext, WorkbookView};

/// Compact 8-bit opcodes packed into bits `[63..56]` of `PackedOp(u64)`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    PushNum = 1,
    PushBool = 2,
    PushStr = 3,
    PushErr = 4,
    PushBlank = 5,
    LoadCell = 6,
    LoadRangeSum = 7,
    LoadRangeCount = 8,
    LoadRangeAvg = 9,
    LoadRangeMin = 10,
    LoadRangeMax = 11,
    Add = 12,
    Sub = 13,
    Mul = 14,
    Div = 15,
    Pow = 16,
    Concat = 17,
    Neg = 18,
    Percent = 19,
    CmpEq = 20,
    CmpNe = 21,
    CmpLt = 22,
    CmpLe = 23,
    CmpGt = 24,
    CmpGe = 25,
    JumpIfFalse = 26,
    Jump = 27,
    JumpIfNotErr = 28,
    CallBuiltin = 29,
    Halt = 30,
}

impl Opcode {
    #[inline]
    pub fn from_u8(b: u8) -> Option<Self> {
        match b {
            1 => Some(Opcode::PushNum),
            2 => Some(Opcode::PushBool),
            3 => Some(Opcode::PushStr),
            4 => Some(Opcode::PushErr),
            5 => Some(Opcode::PushBlank),
            6 => Some(Opcode::LoadCell),
            7 => Some(Opcode::LoadRangeSum),
            8 => Some(Opcode::LoadRangeCount),
            9 => Some(Opcode::LoadRangeAvg),
            10 => Some(Opcode::LoadRangeMin),
            11 => Some(Opcode::LoadRangeMax),
            12 => Some(Opcode::Add),
            13 => Some(Opcode::Sub),
            14 => Some(Opcode::Mul),
            15 => Some(Opcode::Div),
            16 => Some(Opcode::Pow),
            17 => Some(Opcode::Concat),
            18 => Some(Opcode::Neg),
            19 => Some(Opcode::Percent),
            20 => Some(Opcode::CmpEq),
            21 => Some(Opcode::CmpNe),
            22 => Some(Opcode::CmpLt),
            23 => Some(Opcode::CmpLe),
            24 => Some(Opcode::CmpGt),
            25 => Some(Opcode::CmpGe),
            26 => Some(Opcode::JumpIfFalse),
            27 => Some(Opcode::Jump),
            28 => Some(Opcode::JumpIfNotErr),
            29 => Some(Opcode::CallBuiltin),
            30 => Some(Opcode::Halt),
            _ => None,
        }
    }
}

/// Bit-packed 64-bit VM instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedOp(pub u64);

impl PackedOp {
    #[inline]
    pub const fn encode(op: Opcode, flags: u8, aux16: u16, imm32: u32) -> Self {
        let w =
            ((op as u64) << 56) | ((flags as u64) << 48) | ((aux16 as u64) << 32) | (imm32 as u64);
        Self(w)
    }

    #[inline]
    pub fn opcode(self) -> Option<Opcode> {
        Opcode::from_u8((self.0 >> 56) as u8)
    }

    #[inline]
    pub const fn flags(self) -> u8 {
        ((self.0 >> 48) & 0xFF) as u8
    }

    #[inline]
    pub const fn aux16(self) -> u16 {
        ((self.0 >> 32) & 0xFFFF) as u16
    }

    #[inline]
    pub const fn imm32(self) -> u32 {
        (self.0 & 0xFFFF_FFFF) as u32
    }
}

/// Fast-path builtin functions directly supported by the bytecode VM.
#[repr(u16)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmBuiltin {
    Abs = 1,
    Round = 2,
    Int = 3,
    Sqrt = 4,
    Ln = 5,
    Exp = 6,
    Floor = 7,
    Ceiling = 8,
    Min = 9,
    Max = 10,
    Sum = 11,
    Average = 12,
    And = 13,
    Or = 14,
    Not = 15,
    Len = 16,
    Upper = 17,
    Lower = 18,
    Trim = 19,
    IsBlank = 20,
    IsNumber = 21,
    IsError = 22,
}

impl VmBuiltin {
    pub fn from_name(upper: &str) -> Option<Self> {
        match upper {
            "ABS" => Some(Self::Abs),
            "ROUND" => Some(Self::Round),
            "INT" => Some(Self::Int),
            "SQRT" => Some(Self::Sqrt),
            "LN" => Some(Self::Ln),
            "EXP" => Some(Self::Exp),
            "FLOOR" | "FLOOR.MATH" => Some(Self::Floor),
            "CEILING" | "CEILING.MATH" => Some(Self::Ceiling),
            "MIN" => Some(Self::Min),
            "MAX" => Some(Self::Max),
            "SUM" => Some(Self::Sum),
            "AVERAGE" => Some(Self::Average),
            "AND" => Some(Self::And),
            "OR" => Some(Self::Or),
            "NOT" => Some(Self::Not),
            "LEN" => Some(Self::Len),
            "UPPER" => Some(Self::Upper),
            "LOWER" => Some(Self::Lower),
            "TRIM" => Some(Self::Trim),
            "ISBLANK" => Some(Self::IsBlank),
            "ISNUMBER" => Some(Self::IsNumber),
            "ISERROR" => Some(Self::IsError),
            _ => None,
        }
    }

    pub fn from_u16(id: u16) -> Option<Self> {
        match id {
            1 => Some(Self::Abs),
            2 => Some(Self::Round),
            3 => Some(Self::Int),
            4 => Some(Self::Sqrt),
            5 => Some(Self::Ln),
            6 => Some(Self::Exp),
            7 => Some(Self::Floor),
            8 => Some(Self::Ceiling),
            9 => Some(Self::Min),
            10 => Some(Self::Max),
            11 => Some(Self::Sum),
            12 => Some(Self::Average),
            13 => Some(Self::And),
            14 => Some(Self::Or),
            15 => Some(Self::Not),
            16 => Some(Self::Len),
            17 => Some(Self::Upper),
            18 => Some(Self::Lower),
            19 => Some(Self::Trim),
            20 => Some(Self::IsBlank),
            21 => Some(Self::IsNumber),
            22 => Some(Self::IsError),
            _ => None,
        }
    }
}

/// Compiled linear bytecode chunk ready for repeated zero-AST-walk execution.
#[derive(Debug, Clone)]
pub struct CompiledFormulaChunk {
    pub ops: Vec<PackedOp>,
    pub num_pool: Vec<f64>,
    pub str_pool: Vec<String>,
    pub err_pool: Vec<CalcError>,
    pub cell_pool: Vec<(SheetId, CellAddr)>,
    pub rect_pool: Vec<(SheetId, CellRect)>,
    pub constant_folds: u32,
    pub peephole_elisions: u32,
}

impl CompiledFormulaChunk {
    fn new() -> Self {
        Self {
            ops: Vec::with_capacity(16),
            num_pool: Vec::new(),
            str_pool: Vec::new(),
            err_pool: Vec::new(),
            cell_pool: Vec::new(),
            rect_pool: Vec::new(),
            constant_folds: 0,
            peephole_elisions: 0,
        }
    }

    pub fn code_bytes(&self) -> usize {
        self.ops.len() * std::mem::size_of::<PackedOp>()
    }

    fn intern_num(&mut self, n: f64) -> u32 {
        let bits = n.to_bits();
        for (i, v) in self.num_pool.iter().enumerate() {
            if v.to_bits() == bits {
                return i as u32;
            }
        }
        let idx = self.num_pool.len() as u32;
        self.num_pool.push(n);
        idx
    }

    fn intern_str(&mut self, s: &str) -> u32 {
        for (i, existing) in self.str_pool.iter().enumerate() {
            if existing == s {
                return i as u32;
            }
        }
        let idx = self.str_pool.len() as u32;
        self.str_pool.push(s.to_owned());
        idx
    }

    fn intern_err(&mut self, e: CalcError) -> u32 {
        for (i, existing) in self.err_pool.iter().enumerate() {
            if *existing == e {
                return i as u32;
            }
        }
        let idx = self.err_pool.len() as u32;
        self.err_pool.push(e);
        idx
    }

    fn intern_cell(&mut self, sheet: SheetId, addr: CellAddr) -> u32 {
        for (i, &(s, a)) in self.cell_pool.iter().enumerate() {
            if s == sheet && a == addr {
                return i as u32;
            }
        }
        let idx = self.cell_pool.len() as u32;
        self.cell_pool.push((sheet, addr));
        idx
    }

    fn intern_rect(&mut self, sheet: SheetId, rect: CellRect) -> u32 {
        for (i, &(s, r)) in self.rect_pool.iter().enumerate() {
            if s == sheet && r == rect {
                return i as u32;
            }
        }
        let idx = self.rect_pool.len() as u32;
        self.rect_pool.push((sheet, rect));
        idx
    }
}

/// Compiles a pure scalar/aggregate `Expr` into a bit-packed `CompiledFormulaChunk` with
/// constant folding and algebraic peephole simplifications.
/// Returns `None` if the expression requires full dynamic-array/HOF/reference AST evaluation.
pub fn compile_expr_to_bytecode(
    expr: &Expr,
    current_sheet: SheetId,
    view: &dyn WorkbookView,
) -> Option<CompiledFormulaChunk> {
    let mut chunk = CompiledFormulaChunk::new();
    emit_expr(expr, current_sheet, view, &mut chunk, 0)?;
    chunk.ops.push(PackedOp::encode(Opcode::Halt, 0, 0, 0));
    Some(chunk)
}

fn resolve_sheet_qual(
    qual: &SheetQual,
    current: SheetId,
    view: &dyn WorkbookView,
) -> Option<SheetId> {
    match qual {
        SheetQual::Local => Some(current),
        SheetQual::Named(name) => view.sheet_id_by_name(name),
    }
}

fn try_const_f64(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::Number(n) => Some(*n),
        Expr::Paren(inner) => try_const_f64(inner),
        Expr::UnaryNeg(inner) => try_const_f64(inner).map(|v| -v),
        Expr::UnaryPlus(inner) => try_const_f64(inner),
        Expr::Percent(inner) => try_const_f64(inner).map(|v| v * 0.01),
        _ => None,
    }
}

fn emit_expr(
    expr: &Expr,
    current_sheet: SheetId,
    view: &dyn WorkbookView,
    chunk: &mut CompiledFormulaChunk,
    depth: usize,
) -> Option<()> {
    if depth > 64 {
        return None;
    }
    match expr {
        Expr::Number(n) => {
            let idx = chunk.intern_num(*n);
            chunk.ops.push(PackedOp::encode(Opcode::PushNum, 0, 0, idx));
            Some(())
        }
        Expr::Bool(b) => {
            chunk
                .ops
                .push(PackedOp::encode(Opcode::PushBool, 0, 0, u32::from(*b)));
            Some(())
        }
        Expr::Text(s) => {
            let idx = chunk.intern_str(s);
            chunk.ops.push(PackedOp::encode(Opcode::PushStr, 0, 0, idx));
            Some(())
        }
        Expr::ErrorLit(e) => {
            let idx = chunk.intern_err(*e);
            chunk.ops.push(PackedOp::encode(Opcode::PushErr, 0, 0, idx));
            Some(())
        }
        Expr::Omitted => {
            chunk.ops.push(PackedOp::encode(Opcode::PushBlank, 0, 0, 0));
            Some(())
        }
        Expr::Paren(inner) => emit_expr(inner, current_sheet, view, chunk, depth + 1),
        Expr::Cell(sheet, anchor) => {
            let sid = resolve_sheet_qual(sheet, current_sheet, view)?;
            let idx = chunk.intern_cell(sid, anchor.addr);
            chunk
                .ops
                .push(PackedOp::encode(Opcode::LoadCell, 0, sid.0, idx));
            Some(())
        }
        Expr::UnaryNeg(inner) => {
            if let Expr::UnaryNeg(inner2) = inner.as_ref() {
                chunk.peephole_elisions += 1;
                return emit_expr(inner2, current_sheet, view, chunk, depth + 1);
            }
            if let Some(c) = try_const_f64(expr) {
                chunk.constant_folds += 1;
                let idx = chunk.intern_num(c);
                chunk.ops.push(PackedOp::encode(Opcode::PushNum, 0, 0, idx));
                return Some(());
            }
            emit_expr(inner, current_sheet, view, chunk, depth + 1)?;
            chunk.ops.push(PackedOp::encode(Opcode::Neg, 0, 0, 0));
            Some(())
        }
        Expr::UnaryPlus(inner) => emit_expr(inner, current_sheet, view, chunk, depth + 1),
        Expr::Percent(inner) => {
            if let Some(c) = try_const_f64(expr) {
                chunk.constant_folds += 1;
                let idx = chunk.intern_num(c);
                chunk.ops.push(PackedOp::encode(Opcode::PushNum, 0, 0, idx));
                return Some(());
            }
            emit_expr(inner, current_sheet, view, chunk, depth + 1)?;
            chunk.ops.push(PackedOp::encode(Opcode::Percent, 0, 0, 0));
            Some(())
        }
        Expr::Binary(op, lhs, rhs) => {
            // Constant folding on numeric literals
            if let (Some(a), Some(b)) = (try_const_f64(lhs), try_const_f64(rhs)) {
                let folded = match op {
                    BinOp::Add => Some(a + b),
                    BinOp::Sub => Some(a - b),
                    BinOp::Mul => Some(a * b),
                    BinOp::Div if b != 0.0 => Some(a / b),
                    BinOp::Pow => Some(a.powf(b)),
                    _ => None,
                };
                if let Some(res) = folded.filter(|v| v.is_finite()) {
                    chunk.constant_folds += 1;
                    let idx = chunk.intern_num(res);
                    chunk.ops.push(PackedOp::encode(Opcode::PushNum, 0, 0, idx));
                    return Some(());
                }
            }
            if *op == BinOp::Add && try_const_f64(rhs) == Some(0.0) {
                chunk.peephole_elisions += 1;
                return emit_expr(lhs, current_sheet, view, chunk, depth + 1);
            }
            if *op == BinOp::Mul && try_const_f64(rhs) == Some(1.0) {
                chunk.peephole_elisions += 1;
                return emit_expr(lhs, current_sheet, view, chunk, depth + 1);
            }
            emit_expr(lhs, current_sheet, view, chunk, depth + 1)?;
            emit_expr(rhs, current_sheet, view, chunk, depth + 1)?;
            let opcode = match op {
                BinOp::Add => Opcode::Add,
                BinOp::Sub => Opcode::Sub,
                BinOp::Mul => Opcode::Mul,
                BinOp::Div => Opcode::Div,
                BinOp::Pow => Opcode::Pow,
                BinOp::Concat => Opcode::Concat,
                BinOp::Eq => Opcode::CmpEq,
                BinOp::Ne => Opcode::CmpNe,
                BinOp::Lt => Opcode::CmpLt,
                BinOp::Le => Opcode::CmpLe,
                BinOp::Gt => Opcode::CmpGt,
                BinOp::Ge => Opcode::CmpGe,
            };
            chunk.ops.push(PackedOp::encode(opcode, 0, 0, 0));
            Some(())
        }
        Expr::Call(name, args) => emit_call(name, args, current_sheet, view, chunk, depth),
        _ => None,
    }
}

fn extract_single_rect(
    expr: &Expr,
    current_sheet: SheetId,
    view: &dyn WorkbookView,
) -> Option<(SheetId, CellRect)> {
    match expr {
        Expr::Range(sheet, start, end) => {
            let sid = resolve_sheet_qual(sheet, current_sheet, view)?;
            let rect = CellRect {
                min_row: start.addr.row.min(end.addr.row),
                min_col: start.addr.col.min(end.addr.col),
                max_row: start.addr.row.max(end.addr.row),
                max_col: start.addr.col.max(end.addr.col),
            };
            Some((sid, rect))
        }
        Expr::FullColRange(sheet, start_col, end_col) => {
            let sid = resolve_sheet_qual(sheet, current_sheet, view)?;
            let rect = CellRect {
                min_row: 1,
                min_col: (*start_col).min(*end_col),
                max_row: EXCEL_MAX_ROWS,
                max_col: (*start_col).max(*end_col),
            };
            Some((sid, rect))
        }
        Expr::FullRowRange(sheet, start_row, end_row) => {
            let sid = resolve_sheet_qual(sheet, current_sheet, view)?;
            let rect = CellRect {
                min_row: (*start_row).min(*end_row),
                min_col: 1,
                max_row: (*start_row).max(*end_row),
                max_col: EXCEL_MAX_COLS,
            };
            Some((sid, rect))
        }
        _ => None,
    }
}

fn emit_call(
    name: &str,
    args: &[Expr],
    current_sheet: SheetId,
    view: &dyn WorkbookView,
    chunk: &mut CompiledFormulaChunk,
    depth: usize,
) -> Option<()> {
    let upper = name.to_ascii_uppercase();
    // Short-circuit IF(cond, then_expr, [else_expr])
    if upper == "IF" && (args.len() == 2 || args.len() == 3) {
        emit_expr(&args[0], current_sheet, view, chunk, depth + 1)?;
        let jf_pos = chunk.ops.len();
        chunk
            .ops
            .push(PackedOp::encode(Opcode::JumpIfFalse, 0, 0, 0));
        emit_expr(&args[1], current_sheet, view, chunk, depth + 1)?;
        let jmp_end_pos = chunk.ops.len();
        chunk.ops.push(PackedOp::encode(Opcode::Jump, 0, 0, 0));
        let else_ip = chunk.ops.len() as u32;
        chunk.ops[jf_pos] = PackedOp::encode(Opcode::JumpIfFalse, 0, 0, else_ip);
        if args.len() == 3 {
            emit_expr(&args[2], current_sheet, view, chunk, depth + 1)?;
        } else {
            chunk.ops.push(PackedOp::encode(Opcode::PushBool, 0, 0, 0));
        }
        let end_ip = chunk.ops.len() as u32;
        chunk.ops[jmp_end_pos] = PackedOp::encode(Opcode::Jump, 0, 0, end_ip);
        return Some(());
    }

    // Short-circuit IFERROR(val, fallback)
    if upper == "IFERROR" && args.len() == 2 {
        emit_expr(&args[0], current_sheet, view, chunk, depth + 1)?;
        let jne_pos = chunk.ops.len();
        chunk
            .ops
            .push(PackedOp::encode(Opcode::JumpIfNotErr, 0, 0, 0));
        emit_expr(&args[1], current_sheet, view, chunk, depth + 1)?;
        let end_ip = chunk.ops.len() as u32;
        chunk.ops[jne_pos] = PackedOp::encode(Opcode::JumpIfNotErr, 0, 0, end_ip);
        return Some(());
    }

    // Direct Zone-Map fused single-range aggregate opcodes
    if args.len() == 1 {
        if let Some((sid, rect)) = extract_single_rect(&args[0], current_sheet, view) {
            let agg_op = match upper.as_str() {
                "SUM" => Some(Opcode::LoadRangeSum),
                "COUNT" => Some(Opcode::LoadRangeCount),
                "AVERAGE" => Some(Opcode::LoadRangeAvg),
                "MIN" => Some(Opcode::LoadRangeMin),
                "MAX" => Some(Opcode::LoadRangeMax),
                _ => None,
            };
            if let Some(op) = agg_op {
                let r_idx = chunk.intern_rect(sid, rect);
                chunk.ops.push(PackedOp::encode(op, 0, sid.0, r_idx));
                return Some(());
            }
        }
    }

    // General fast-path scalar builtins
    let builtin = VmBuiltin::from_name(&upper)?;
    if args.len() > 250 {
        return None;
    }
    for a in args {
        emit_expr(a, current_sheet, view, chunk, depth + 1)?;
    }
    chunk.ops.push(PackedOp::encode(
        Opcode::CallBuiltin,
        args.len() as u8,
        builtin as u16,
        0,
    ));
    Some(())
}

#[inline]
fn to_num(v: &CellValue) -> Result<f64, CalcError> {
    match v {
        CellValue::Number(n) => Ok(*n),
        CellValue::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        CellValue::Blank => Ok(0.0),
        CellValue::Error(e) => Err(*e),
        CellValue::Text(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or(CalcError::Value),
    }
}

#[inline]
fn to_bool(v: &CellValue) -> Result<bool, CalcError> {
    match v {
        CellValue::Bool(b) => Ok(*b),
        CellValue::Number(n) => Ok(*n != 0.0),
        CellValue::Blank => Ok(false),
        CellValue::Error(e) => Err(*e),
        CellValue::Text(s) => {
            if s.eq_ignore_ascii_case("TRUE") {
                Ok(true)
            } else if s.eq_ignore_ascii_case("FALSE") {
                Ok(false)
            } else {
                Err(CalcError::Value)
            }
        }
    }
}

#[inline]
fn to_text(v: &CellValue) -> Result<String, CalcError> {
    match v {
        CellValue::Text(s) => Ok(s.clone()),
        CellValue::Blank => Ok(String::new()),
        CellValue::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_owned()),
        CellValue::Number(n) => Ok(format!("{}", n)),
        CellValue::Error(e) => Err(*e),
    }
}

/// Executes a `CompiledFormulaChunk` using a tight loop with Zone-Map accelerated range opcodes.
pub fn execute_bytecode(
    chunk: &CompiledFormulaChunk,
    view: &dyn WorkbookView,
    plan: &mut QueryPlanContext,
) -> CellValue {
    let mut stack: Vec<CellValue> = Vec::with_capacity(16);
    let mut ip = 0usize;
    let ops = &chunk.ops;

    while ip < ops.len() {
        if plan.budget.tick().is_err() {
            return CellValue::Error(CalcError::Calc);
        }
        let ins = ops[ip];
        ip += 1;
        let Some(op) = ins.opcode() else {
            return CellValue::Error(CalcError::Calc);
        };
        match op {
            Opcode::Halt => break,
            Opcode::PushNum => {
                let n = chunk
                    .num_pool
                    .get(ins.imm32() as usize)
                    .copied()
                    .unwrap_or(0.0);
                stack.push(CellValue::Number(n));
            }
            Opcode::PushBool => stack.push(CellValue::Bool(ins.imm32() != 0)),
            Opcode::PushStr => {
                let s = chunk
                    .str_pool
                    .get(ins.imm32() as usize)
                    .cloned()
                    .unwrap_or_default();
                stack.push(CellValue::Text(s));
            }
            Opcode::PushErr => {
                let e = chunk
                    .err_pool
                    .get(ins.imm32() as usize)
                    .copied()
                    .unwrap_or(CalcError::Calc);
                stack.push(CellValue::Error(e));
            }
            Opcode::PushBlank => stack.push(CellValue::Blank),
            Opcode::LoadCell => {
                let Some(&(sid, addr)) = chunk.cell_pool.get(ins.imm32() as usize) else {
                    return CellValue::Error(CalcError::Ref);
                };
                let val = view
                    .sheet(sid)
                    .map(|sh| sh.get_value(addr))
                    .unwrap_or(CellValue::Error(CalcError::Ref));
                stack.push(val);
            }
            Opcode::LoadRangeSum
            | Opcode::LoadRangeCount
            | Opcode::LoadRangeAvg
            | Opcode::LoadRangeMin
            | Opcode::LoadRangeMax => {
                let Some(&(sid, rect)) = chunk.rect_pool.get(ins.imm32() as usize) else {
                    return CellValue::Error(CalcError::Ref);
                };
                let Some(sheet) = view.sheet(sid) else {
                    stack.push(CellValue::Error(CalcError::Ref));
                    continue;
                };
                let agg_res = plan.aggregate_rect_fast(sheet, rect);
                let out = match agg_res {
                    Err(e) => CellValue::Error(e),
                    Ok(agg) => match op {
                        Opcode::LoadRangeSum => CellValue::Number(agg.sum),
                        Opcode::LoadRangeCount => CellValue::Number(agg.count as f64),
                        Opcode::LoadRangeAvg => {
                            if agg.count == 0 {
                                CellValue::Error(CalcError::DivZero)
                            } else {
                                CellValue::Number(agg.sum / (agg.count as f64))
                            }
                        }
                        Opcode::LoadRangeMin => {
                            if agg.count == 0 {
                                CellValue::Number(0.0)
                            } else {
                                CellValue::Number(agg.min)
                            }
                        }
                        Opcode::LoadRangeMax => {
                            if agg.count == 0 {
                                CellValue::Number(0.0)
                            } else {
                                CellValue::Number(agg.max)
                            }
                        }
                        _ => CellValue::Blank,
                    },
                };
                stack.push(out);
            }
            Opcode::Neg => {
                let Some(v) = stack.pop() else {
                    return CellValue::Error(CalcError::Calc);
                };
                let res = match to_num(&v) {
                    Ok(n) => CellValue::Number(if n == 0.0 { 0.0 } else { -n }),
                    Err(e) => CellValue::Error(e),
                };
                stack.push(res);
            }
            Opcode::Percent => {
                let Some(v) = stack.pop() else {
                    return CellValue::Error(CalcError::Calc);
                };
                let res = match to_num(&v) {
                    Ok(n) => CellValue::Number(n * 0.01),
                    Err(e) => CellValue::Error(e),
                };
                stack.push(res);
            }
            Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div | Opcode::Pow => {
                let (Some(rhs), Some(lhs)) = (stack.pop(), stack.pop()) else {
                    return CellValue::Error(CalcError::Calc);
                };
                let res = match (to_num(&lhs), to_num(&rhs)) {
                    (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
                    (Ok(a), Ok(b)) => match op {
                        Opcode::Add => CellValue::Number(a + b),
                        Opcode::Sub => CellValue::Number(a - b),
                        Opcode::Mul => CellValue::Number(a * b),
                        Opcode::Div => {
                            if b == 0.0 {
                                CellValue::Error(CalcError::DivZero)
                            } else {
                                CellValue::Number(a / b)
                            }
                        }
                        Opcode::Pow => {
                            let p = a.powf(b);
                            if p.is_finite() {
                                CellValue::Number(p)
                            } else {
                                CellValue::Error(CalcError::Num)
                            }
                        }
                        _ => CellValue::Blank,
                    },
                };
                stack.push(res);
            }
            Opcode::Concat => {
                let (Some(rhs), Some(lhs)) = (stack.pop(), stack.pop()) else {
                    return CellValue::Error(CalcError::Calc);
                };
                let res = match (to_text(&lhs), to_text(&rhs)) {
                    (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
                    (Ok(mut a), Ok(b)) => {
                        a.push_str(&b);
                        CellValue::Text(a)
                    }
                };
                stack.push(res);
            }
            Opcode::CmpEq
            | Opcode::CmpNe
            | Opcode::CmpLt
            | Opcode::CmpLe
            | Opcode::CmpGt
            | Opcode::CmpGe => {
                let (Some(rhs), Some(lhs)) = (stack.pop(), stack.pop()) else {
                    return CellValue::Error(CalcError::Calc);
                };
                let res = compare_cell_values(op, &lhs, &rhs);
                stack.push(res);
            }
            Opcode::Jump => {
                ip = ins.imm32() as usize;
            }
            Opcode::JumpIfFalse => {
                let Some(cond) = stack.pop() else {
                    return CellValue::Error(CalcError::Calc);
                };
                match to_bool(&cond) {
                    Err(e) => {
                        stack.push(CellValue::Error(e));
                        break;
                    }
                    Ok(false) => {
                        ip = ins.imm32() as usize;
                    }
                    Ok(true) => {}
                }
            }
            Opcode::JumpIfNotErr => {
                if let Some(top) = stack.last() {
                    if !matches!(top, CellValue::Error(_)) {
                        ip = ins.imm32() as usize;
                    } else {
                        let _ = stack.pop();
                    }
                }
            }
            Opcode::CallBuiltin => {
                let argc = ins.flags() as usize;
                let Some(builtin) = VmBuiltin::from_u16(ins.aux16()) else {
                    return CellValue::Error(CalcError::Name);
                };
                if stack.len() < argc {
                    return CellValue::Error(CalcError::Calc);
                }
                let start = stack.len() - argc;
                let args: Vec<CellValue> = stack.drain(start..).collect();
                stack.push(eval_vm_builtin(builtin, &args));
            }
        }
    }
    stack.pop().unwrap_or(CellValue::Blank)
}

fn compare_cell_values(op: Opcode, lhs: &CellValue, rhs: &CellValue) -> CellValue {
    if let CellValue::Error(e) = lhs {
        return CellValue::Error(*e);
    }
    if let CellValue::Error(e) = rhs {
        return CellValue::Error(*e);
    }
    let ord = match (lhs, rhs) {
        (CellValue::Number(a), CellValue::Number(b)) => a.total_cmp(b),
        (CellValue::Number(a), CellValue::Blank) => a.total_cmp(&0.0),
        (CellValue::Blank, CellValue::Number(b)) => 0.0f64.total_cmp(b),
        (CellValue::Text(a), CellValue::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (CellValue::Text(a), CellValue::Blank) => a.cmp(&String::new()),
        (CellValue::Blank, CellValue::Text(b)) => String::new().cmp(b),
        (CellValue::Bool(a), CellValue::Bool(b)) => a.cmp(b),
        (CellValue::Bool(a), CellValue::Blank) => a.cmp(&false),
        (CellValue::Blank, CellValue::Bool(b)) => false.cmp(b),
        (CellValue::Blank, CellValue::Blank) => std::cmp::Ordering::Equal,
        (CellValue::Number(_), CellValue::Text(_)) => std::cmp::Ordering::Less,
        (CellValue::Text(_), CellValue::Number(_)) => std::cmp::Ordering::Greater,
        (CellValue::Bool(_), _) => std::cmp::Ordering::Greater,
        (_, CellValue::Bool(_)) => std::cmp::Ordering::Less,
        _ => std::cmp::Ordering::Equal,
    };
    let b = match op {
        Opcode::CmpEq => ord == std::cmp::Ordering::Equal,
        Opcode::CmpNe => ord != std::cmp::Ordering::Equal,
        Opcode::CmpLt => ord == std::cmp::Ordering::Less,
        Opcode::CmpLe => ord != std::cmp::Ordering::Greater,
        Opcode::CmpGt => ord == std::cmp::Ordering::Greater,
        Opcode::CmpGe => ord != std::cmp::Ordering::Less,
        _ => false,
    };
    CellValue::Bool(b)
}

fn eval_vm_builtin(builtin: VmBuiltin, args: &[CellValue]) -> CellValue {
    match builtin {
        VmBuiltin::Abs => args
            .first()
            .map(|v| match to_num(v) {
                Ok(n) => CellValue::Number(n.abs()),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Int => args
            .first()
            .map(|v| match to_num(v) {
                Ok(n) => CellValue::Number(n.floor()),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Sqrt => args
            .first()
            .map(|v| match to_num(v) {
                Ok(n) if n >= 0.0 => CellValue::Number(n.sqrt()),
                Ok(_) => CellValue::Error(CalcError::Num),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Ln => args
            .first()
            .map(|v| match to_num(v) {
                Ok(n) if n > 0.0 => CellValue::Number(n.ln()),
                Ok(_) => CellValue::Error(CalcError::Num),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Exp => args
            .first()
            .map(|v| match to_num(v) {
                Ok(n) => {
                    let r = n.exp();
                    if r.is_finite() {
                        CellValue::Number(r)
                    } else {
                        CellValue::Error(CalcError::Num)
                    }
                }
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Round => {
            if args.len() != 2 {
                return CellValue::Error(CalcError::Value);
            }
            match (to_num(&args[0]), to_num(&args[1])) {
                (Ok(n), Ok(d)) => {
                    let factor = 10f64.powf(d.trunc());
                    if !factor.is_finite() || factor == 0.0 {
                        CellValue::Number(0.0)
                    } else {
                        CellValue::Number((n * factor).round() / factor)
                    }
                }
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        VmBuiltin::Floor => {
            let Some(first) = args.first() else {
                return CellValue::Error(CalcError::Value);
            };
            let sig = args.get(1).map(to_num).transpose();
            match (to_num(first), sig) {
                (Ok(n), Ok(Some(s))) if s != 0.0 => CellValue::Number((n / s).floor() * s),
                (Ok(n), Ok(None)) => CellValue::Number(n.floor()),
                (Ok(_), Ok(Some(_))) => CellValue::Error(CalcError::DivZero),
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        VmBuiltin::Ceiling => {
            let Some(first) = args.first() else {
                return CellValue::Error(CalcError::Value);
            };
            let sig = args.get(1).map(to_num).transpose();
            match (to_num(first), sig) {
                (Ok(n), Ok(Some(s))) if s != 0.0 => CellValue::Number((n / s).ceil() * s),
                (Ok(n), Ok(None)) => CellValue::Number(n.ceil()),
                (Ok(_), Ok(Some(_))) => CellValue::Error(CalcError::DivZero),
                (Err(e), _) | (_, Err(e)) => CellValue::Error(e),
            }
        }
        VmBuiltin::Sum | VmBuiltin::Average | VmBuiltin::Min | VmBuiltin::Max => {
            let mut sum = 0.0;
            let mut cnt = 0u64;
            let mut min_v = f64::INFINITY;
            let mut max_v = f64::NEG_INFINITY;
            for a in args {
                match to_num(a) {
                    Ok(n) => {
                        sum += n;
                        cnt += 1;
                        if n < min_v {
                            min_v = n;
                        }
                        if n > max_v {
                            max_v = n;
                        }
                    }
                    Err(e) => return CellValue::Error(e),
                }
            }
            match builtin {
                VmBuiltin::Sum => CellValue::Number(sum),
                VmBuiltin::Average => {
                    if cnt == 0 {
                        CellValue::Error(CalcError::DivZero)
                    } else {
                        CellValue::Number(sum / cnt as f64)
                    }
                }
                VmBuiltin::Min => CellValue::Number(if cnt == 0 { 0.0 } else { min_v }),
                VmBuiltin::Max => CellValue::Number(if cnt == 0 { 0.0 } else { max_v }),
                _ => CellValue::Blank,
            }
        }
        VmBuiltin::And => {
            for a in args {
                match to_bool(a) {
                    Ok(false) => return CellValue::Bool(false),
                    Ok(true) => {}
                    Err(e) => return CellValue::Error(e),
                }
            }
            CellValue::Bool(true)
        }
        VmBuiltin::Or => {
            for a in args {
                match to_bool(a) {
                    Ok(true) => return CellValue::Bool(true),
                    Ok(false) => {}
                    Err(e) => return CellValue::Error(e),
                }
            }
            CellValue::Bool(false)
        }
        VmBuiltin::Not => args
            .first()
            .map(|v| match to_bool(v) {
                Ok(b) => CellValue::Bool(!b),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Len => args
            .first()
            .map(|v| match to_text(v) {
                Ok(s) => CellValue::Number(s.chars().count() as f64),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Upper => args
            .first()
            .map(|v| match to_text(v) {
                Ok(s) => CellValue::Text(s.to_uppercase()),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Lower => args
            .first()
            .map(|v| match to_text(v) {
                Ok(s) => CellValue::Text(s.to_lowercase()),
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::Trim => args
            .first()
            .map(|v| match to_text(v) {
                Ok(s) => {
                    let parts: Vec<&str> = s.split_whitespace().collect();
                    CellValue::Text(parts.join(" "))
                }
                Err(e) => CellValue::Error(e),
            })
            .unwrap_or(CellValue::Error(CalcError::Value)),
        VmBuiltin::IsBlank => CellValue::Bool(matches!(args.first(), Some(CellValue::Blank))),
        VmBuiltin::IsNumber => CellValue::Bool(matches!(args.first(), Some(CellValue::Number(_)))),
        VmBuiltin::IsError => CellValue::Bool(matches!(args.first(), Some(CellValue::Error(_)))),
    }
}

/// 64-bit word bitboard dirty-mask propagation engine for fast incremental DAG wave scheduling.
///
/// Assigns compact dense node IDs `0..N` to formula coordinates and propagates dirty bits
/// across 64-bit frontier words (`u64::trailing_zeros()`) without hash-set allocations per hop.
#[derive(Debug, Clone, Default)]
pub struct DirtyBitboardPropagator {
    coord_to_id: HashMap<PackedCoord, u32>,
    id_to_coord: Vec<PackedCoord>,
    /// Adjacency list: `dependents[u]` lists all dense node IDs directly depending on `u`.
    dependents: Vec<Vec<u32>>,
    /// Dense 64-bit dirty bitset (`dirty_words[id >> 6] & (1 << (id & 63))`).
    dirty_words: Vec<u64>,
    /// Topological level (wave index) per node for level-batched evaluation.
    topo_levels: Vec<u32>,
}

impl DirtyBitboardPropagator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a formula coordinate and returns its dense ID.
    pub fn register_node(&mut self, coord: PackedCoord) -> u32 {
        let clean = coord.without_anchors();
        if let Some(&id) = self.coord_to_id.get(&clean) {
            return id;
        }
        let id = self.id_to_coord.len() as u32;
        self.coord_to_id.insert(clean, id);
        self.id_to_coord.push(clean);
        self.dependents.push(Vec::new());
        self.topo_levels.push(0);
        let needed_words = (self.id_to_coord.len() + 63) >> 6;
        if self.dirty_words.len() < needed_words {
            self.dirty_words.resize(needed_words, 0);
        }
        id
    }

    /// Adds a directed dependency edge `precedent -> dependent`.
    pub fn add_edge(&mut self, precedent: PackedCoord, dependent: PackedCoord) {
        let u = self.register_node(precedent);
        let v = self.register_node(dependent);
        let adj = &mut self.dependents[u as usize];
        if !adj.contains(&v) {
            adj.push(v);
        }
    }

    /// Marks `roots` dirty and propagates dirty bits transitively using 64-bit frontier words.
    /// Returns the total number of marked dirty nodes.
    pub fn propagate_dirty_roots(&mut self, roots: &[PackedCoord]) -> usize {
        self.dirty_words.fill(0);
        let word_count = self.dirty_words.len();
        let mut frontier = vec![0u64; word_count];

        for &r in roots {
            if let Some(&id) = self.coord_to_id.get(&r.without_anchors()) {
                let wi = (id >> 6) as usize;
                let bit = 1u64 << (id & 63);
                self.dirty_words[wi] |= bit;
                frontier[wi] |= bit;
            }
        }

        let mut next_frontier = vec![0u64; word_count];
        let mut level = 0u32;
        self.topo_levels.fill(0);

        loop {
            let mut any_new = false;
            for (wi, &word) in frontier.iter().enumerate() {
                let mut w = word;
                while w != 0 {
                    let b = w.trailing_zeros();
                    w &= w - 1;
                    let u = ((wi as u32) << 6) | b;
                    for &v in &self.dependents[u as usize] {
                        let v_wi = (v >> 6) as usize;
                        let v_bit = 1u64 << (v & 63);
                        if (self.dirty_words[v_wi] & v_bit) == 0 {
                            self.dirty_words[v_wi] |= v_bit;
                            next_frontier[v_wi] |= v_bit;
                            self.topo_levels[v as usize] = level + 1;
                            any_new = true;
                        }
                    }
                }
            }
            if !any_new {
                break;
            }
            level += 1;
            std::mem::swap(&mut frontier, &mut next_frontier);
            next_frontier.fill(0);
        }

        self.dirty_words
            .iter()
            .map(|w| w.count_ones() as usize)
            .sum()
    }

    /// Collects all dirty coordinates grouped into topological dependency waves (BFS levels).
    pub fn dirty_waves(&self) -> Vec<Vec<PackedCoord>> {
        let mut by_level: BTreeMap<u32, Vec<PackedCoord>> = BTreeMap::new();
        for (wi, &word) in self.dirty_words.iter().enumerate() {
            let mut w = word;
            while w != 0 {
                let b = w.trailing_zeros();
                w &= w - 1;
                let id = ((wi as u32) << 6) | b;
                if let Some(&coord) = self.id_to_coord.get(id as usize) {
                    let lv = self.topo_levels.get(id as usize).copied().unwrap_or(0);
                    by_level.entry(lv).or_default().push(coord);
                }
            }
        }
        by_level.into_values().collect()
    }

    #[inline]
    pub fn is_dirty(&self, coord: PackedCoord) -> bool {
        let Some(&id) = self.coord_to_id.get(&coord.without_anchors()) else {
            return false;
        };
        let wi = (id >> 6) as usize;
        let bit = 1u64 << (id & 63);
        (self.dirty_words[wi] & bit) != 0
    }

    pub fn node_count(&self) -> usize {
        self.id_to_coord.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse_formula;
    use xlsx6_grid::{SparseSheet, StoredCell, StyleId};

    struct MiniView(SparseSheet);
    impl WorkbookView for MiniView {
        fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
            (id == SheetId(0)).then_some(&self.0)
        }
        fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
            self.0.name.eq_ignore_ascii_case(name).then_some(SheetId(0))
        }
        fn resolve_defined_name(&self, _: &str) -> Option<(SheetId, CellRect)> {
            None
        }
    }

    #[test]
    fn bytecode_compiler_folds_constants_and_executes_fast_range_ops() {
        let mut sheet = SparseSheet::new("Sheet1");
        for r in 1..=100u32 {
            sheet.set_cell(
                CellAddr { row: r, col: 1 },
                StoredCell {
                    raw_formula: None,
                    value: CellValue::Number(r as f64),
                    style: StyleId(0),
                    is_spill_ghost: false,
                },
            );
        }
        sheet.warm_zone_maps();
        let view = MiniView(sheet);
        let expr = parse_formula("=IF(SUM(A1:A100) > 4000, (10 + 20) * 2 + --A10, 0)").unwrap();
        let chunk = compile_expr_to_bytecode(&expr, SheetId(0), &view).expect("compilable");
        assert!(chunk.constant_folds >= 1);
        assert!(chunk.peephole_elisions >= 1);

        let mut plan = QueryPlanContext::new();
        let out = execute_bytecode(&chunk, &view, &mut plan);
        assert_eq!(out, CellValue::Number(70.0));
    }

    #[test]
    fn dirty_bitboard_propagator_batches_waves() {
        let mut prop = DirtyBitboardPropagator::new();
        let a1 = PackedCoord::pack(SheetId(0), 1, 1, false, false).unwrap();
        let b1 = PackedCoord::pack(SheetId(0), 1, 2, false, false).unwrap();
        let c1 = PackedCoord::pack(SheetId(0), 1, 3, false, false).unwrap();
        let d1 = PackedCoord::pack(SheetId(0), 1, 4, false, false).unwrap();
        prop.add_edge(a1, b1);
        prop.add_edge(b1, c1);
        prop.add_edge(b1, d1);

        let count = prop.propagate_dirty_roots(&[a1]);
        assert_eq!(count, 4);
        assert!(prop.is_dirty(d1));
        let waves = prop.dirty_waves();
        assert_eq!(waves.len(), 3);
        assert_eq!(waves[0], vec![a1]);
        assert_eq!(waves[1], vec![b1]);
        assert_eq!(waves[2].len(), 2);
    }
}
