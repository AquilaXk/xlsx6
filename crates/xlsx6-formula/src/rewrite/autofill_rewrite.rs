use crate::ast::{parse_formula, Expr};
use crate::rewrite::translate_expr_copy;
use crate::stringify::stringify_formula_a1;
use xlsx6_grid::{CalcError, CellAddr, CellRect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillAxisDirection {
    Down,
    Up,
    Right,
    Left,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RewrittenGridFormula {
    pub target_addr: CellAddr,
    pub source_addr: CellAddr,
    pub ast: Expr,
    pub formula_a1: String,
}

pub fn autofill_expr_tile(
    source_rect: CellRect,
    source_exprs: &[Vec<Option<Expr>>],
    target_rect: CellRect,
    direction: FillAxisDirection,
) -> Vec<RewrittenGridFormula> {
    let src_h = (source_rect.max_row - source_rect.min_row + 1) as usize;
    let src_w = (source_rect.max_col - source_rect.min_col + 1) as usize;
    if src_h == 0 || src_w == 0 || source_exprs.len() < src_h {
        return Vec::new();
    }

    let mut out = Vec::new();
    for r in target_rect.min_row..=target_rect.max_row {
        for c in target_rect.min_col..=target_rect.max_col {
            if source_rect.contains(CellAddr { row: r, col: c }) {
                continue;
            }
            let (tile_r, tile_c) = match direction {
                FillAxisDirection::Down => {
                    let dr =
                        (r as i64 - source_rect.min_row as i64).rem_euclid(src_h as i64) as usize;
                    let dc =
                        (c as i64 - source_rect.min_col as i64).rem_euclid(src_w as i64) as usize;
                    (dr, dc)
                }
                FillAxisDirection::Up => {
                    let dist_up = (source_rect.max_row as i64) - (r as i64);
                    let dr = (src_h - 1) - ((dist_up.rem_euclid(src_h as i64)) as usize);
                    let dc =
                        (c as i64 - source_rect.min_col as i64).rem_euclid(src_w as i64) as usize;
                    (dr, dc)
                }
                FillAxisDirection::Right => {
                    let dr =
                        (r as i64 - source_rect.min_row as i64).rem_euclid(src_h as i64) as usize;
                    let dc =
                        (c as i64 - source_rect.min_col as i64).rem_euclid(src_w as i64) as usize;
                    (dr, dc)
                }
                FillAxisDirection::Left => {
                    let dr =
                        (r as i64 - source_rect.min_row as i64).rem_euclid(src_h as i64) as usize;
                    let dist_left = (source_rect.max_col as i64) - (c as i64);
                    let dc = (src_w - 1) - ((dist_left.rem_euclid(src_w as i64)) as usize);
                    (dr, dc)
                }
            };

            if let Some(Some(src_ast)) = source_exprs.get(tile_r).and_then(|row| row.get(tile_c)) {
                let src_addr = CellAddr {
                    row: source_rect.min_row + (tile_r as u32),
                    col: source_rect.min_col + (tile_c as u16),
                };
                let d_row = (r as i64) - (src_addr.row as i64);
                let d_col = (c as i64) - (src_addr.col as i64);
                let moved = translate_expr_copy(src_ast, d_row, d_col);
                let formula_a1 = stringify_formula_a1(&moved);
                out.push(RewrittenGridFormula {
                    target_addr: CellAddr { row: r, col: c },
                    source_addr: src_addr,
                    ast: moved,
                    formula_a1,
                });
            }
        }
    }
    out
}

pub fn copy_formula_string_with_offset(
    raw_formula: &str,
    d_row: i64,
    d_col: i64,
) -> Result<String, CalcError> {
    let ast = parse_formula(raw_formula)?;
    let moved = translate_expr_copy(&ast, d_row, d_col);
    Ok(stringify_formula_a1(&moved))
}
