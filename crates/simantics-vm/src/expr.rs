//! Expression (`0x02`), as confirmed in `docs/research/r3-vm-runtime.md`, "Values":
//! arithmetic in 32 bits truncated to 16 on store, `mod=` of absolute values, division by zero
//! raising 38, flag numbers 0–16 (13 beyond), absolute value, the 32-bit word-pair copy, and
//! operators past [`ExprOp::Wide`] raising 1. Motives on the left are computed and stored as
//! floats; the bitwise operators, `mod=`, absolute value and the 32-bit copy raise 19 on them.

use simantics_asm::operands::{Expr, ExprOp};

use crate::data::Cx;
use crate::error::Error;

/// A flag operand's bit mask. Bit numbers above 16 raise 13. Flag 0 raises nothing and acts on
/// bit 31, outside the stored word, as `1 << (0 - 1)` does on x86 (**inferred** from set, clear
/// and test of flag 0 in game); that negative numbers raise 13 is **inferred**.
fn flag(bit: i16) -> Result<i32, Error> {
    match bit {
        0 => Ok(i32::MIN),
        1..=16 => Ok(1 << (bit - 1)),
        _ => Err(Error::Vm(13)),
    }
}

pub(crate) fn run(cx: &mut Cx, e: &Expr) -> Result<bool, Error> {
    let (lhs, rhs) = (e.lhs, e.rhs);
    match e.op {
        ExprOp::Gt | ExprOp::Lt | ExprOp::Eq | ExprOp::Ge | ExprOp::Le | ExprOp::Ne => {
            let (l, r) = (cx.read(lhs)?, cx.read(rhs)?);
            Ok(match e.op {
                ExprOp::Gt => l > r,
                ExprOp::Lt => l < r,
                ExprOp::Eq => l == r,
                ExprOp::Ge => l >= r,
                ExprOp::Le => l <= r,
                _ => l != r,
            })
        }
        ExprOp::HasFlag => {
            let (l, r) = (cx.read(lhs)?, cx.read(rhs)?);
            Ok(l as i32 & flag(r)? != 0)
        }
        ExprOp::IncLt | ExprOp::DecGt => {
            let step = if e.op == ExprOp::IncLt { 1.0 } else { -1.0 };
            let r = cx.read(rhs)?;
            // A motive counts in floats and compares its truncated value.
            let l = if let Some((id, i, m)) = cx.motive(lhs)? {
                cx.set_motive(id, i, m + step);
                cx.motive(lhs)?.expect("still a motive").2.trunc() as i16
            } else {
                let l = (cx.read(lhs)? as i32 + step as i32) as i16;
                cx.write(lhs, l)?;
                l
            };
            Ok(if e.op == ExprOp::IncLt { l < r } else { l > r })
        }
        ExprOp::Abs => {
            if cx.motive(lhs)?.is_some() {
                return Err(Error::Vm(19));
            }
            let r = cx.read(rhs)?;
            cx.write(lhs, (r as i32).abs() as i16)?;
            Ok(true)
        }
        ExprOp::Wide => {
            // A side that isn't two words raises 19 on the left and 120 on the right.
            let lhs2 = Cx::next_word(lhs).ok_or(Error::Vm(19))?;
            if cx.motive(lhs)?.is_some() {
                return Err(Error::Vm(19));
            }
            let rhs2 = Cx::next_word(rhs).ok_or(Error::Vm(120))?;
            let (a, b) = (cx.read(rhs)?, cx.read(rhs2)?);
            cx.write(lhs, a)?;
            cx.write(lhs2, b)?;
            Ok(true)
        }
        ExprOp::Add
        | ExprOp::Sub
        | ExprOp::Assign
        | ExprOp::Mul
        | ExprOp::Div
        | ExprOp::SetFlag
        | ExprOp::ClearFlag
        | ExprOp::Mod
        | ExprOp::And
        | ExprOp::Or
        | ExprOp::Xor => {
            let r = cx.read(rhs)?;
            if let Some((id, i, m)) = cx.motive(lhs)? {
                let r = r as f32;
                let v = match e.op {
                    ExprOp::Add => m + r,
                    ExprOp::Sub => m - r,
                    ExprOp::Assign => r,
                    ExprOp::Mul => m * r,
                    ExprOp::Div if r == 0.0 => return Err(Error::Vm(38)),
                    ExprOp::Div => m / r,
                    _ => return Err(Error::Vm(19)),
                };
                cx.set_motive(id, i, v);
                return Ok(true);
            }
            let l = if e.op == ExprOp::Assign {
                0
            } else {
                cx.read(lhs)? as i32
            };
            let r = r as i32;
            let v = match e.op {
                ExprOp::Add => l + r,
                ExprOp::Sub => l - r,
                ExprOp::Assign => r,
                ExprOp::Mul => l.wrapping_mul(r),
                ExprOp::Div | ExprOp::Mod if r == 0 => return Err(Error::Vm(38)),
                ExprOp::Div => l / r,
                ExprOp::Mod => l.abs() % r.abs(),
                ExprOp::SetFlag => l | flag(r as i16)?,
                ExprOp::ClearFlag => l & !flag(r as i16)?,
                ExprOp::And => l & r,
                ExprOp::Or => l | r,
                _ => l ^ r,
            };
            cx.write(lhs, v as i16)?;
            Ok(true)
        }
        _ => Err(Error::Vm(1)),
    }
}
