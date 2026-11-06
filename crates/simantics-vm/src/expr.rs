//! Expression (`0x02`), as confirmed in `docs/research/r3-vm-runtime.md`, "Values":
//! arithmetic in 32 bits truncated to 16 on store, `mod=` of absolute values, division by zero
//! raising 38, flag numbers 0–16 (13 beyond), absolute value, the 32-bit word-pair copy, and
//! operators above `0x15` raising 1. Motives on the left are computed and stored as floats;
//! the bitwise operators, `mod=`, absolute value and the 32-bit copy raise 19 on them.

use simantics_asm::operands::Expr;

use crate::data::Cx;
use crate::error::Error;

const GT: u8 = 0x00;
const LT: u8 = 0x01;
const EQ: u8 = 0x02;
const ADD: u8 = 0x03;
const SUB: u8 = 0x04;
const ASSIGN: u8 = 0x05;
const MUL: u8 = 0x06;
const DIV: u8 = 0x07;
const HAS_FLAG: u8 = 0x08;
const SET_FLAG: u8 = 0x09;
const CLEAR_FLAG: u8 = 0x0A;
const INC_LT: u8 = 0x0B;
const MOD: u8 = 0x0C;
const AND: u8 = 0x0D;
const GE: u8 = 0x0E;
const LE: u8 = 0x0F;
const NE: u8 = 0x10;
const DEC_GT: u8 = 0x11;
const OR: u8 = 0x12;
const XOR: u8 = 0x13;
const ABS: u8 = 0x14;
const WIDE: u8 = 0x15;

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
        GT | LT | EQ | GE | LE | NE => {
            let (l, r) = (cx.read(lhs)?, cx.read(rhs)?);
            Ok(match e.op {
                GT => l > r,
                LT => l < r,
                EQ => l == r,
                GE => l >= r,
                LE => l <= r,
                _ => l != r,
            })
        }
        HAS_FLAG => {
            let (l, r) = (cx.read(lhs)?, cx.read(rhs)?);
            Ok(l as i32 & flag(r)? != 0)
        }
        INC_LT | DEC_GT => {
            let step = if e.op == INC_LT { 1.0 } else { -1.0 };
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
            Ok(if e.op == INC_LT { l < r } else { l > r })
        }
        ABS => {
            if cx.motive(lhs)?.is_some() {
                return Err(Error::Vm(19));
            }
            let r = cx.read(rhs)?;
            cx.write(lhs, (r as i32).abs() as i16)?;
            Ok(true)
        }
        WIDE => {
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
        ADD | SUB | ASSIGN | MUL | DIV | SET_FLAG | CLEAR_FLAG | MOD | AND | OR | XOR => {
            let r = cx.read(rhs)?;
            if let Some((id, i, m)) = cx.motive(lhs)? {
                let r = r as f32;
                let v = match e.op {
                    ADD => m + r,
                    SUB => m - r,
                    ASSIGN => r,
                    MUL => m * r,
                    DIV if r == 0.0 => return Err(Error::Vm(38)),
                    DIV => m / r,
                    _ => return Err(Error::Vm(19)),
                };
                cx.set_motive(id, i, v);
                return Ok(true);
            }
            let l = if e.op == ASSIGN { 0 } else { cx.read(lhs)? as i32 };
            let r = r as i32;
            let v = match e.op {
                ADD => l + r,
                SUB => l - r,
                ASSIGN => r,
                MUL => l.wrapping_mul(r),
                DIV | MOD if r == 0 => return Err(Error::Vm(38)),
                DIV => l / r,
                MOD => l.abs() % r.abs(),
                SET_FLAG => l | flag(r as i16)?,
                CLEAR_FLAG => l & !flag(r as i16)?,
                AND => l & r,
                OR => l | r,
                _ => l ^ r,
            };
            cx.write(lhs, v as i16)?;
            Ok(true)
        }
        _ => Err(Error::Vm(1)),
    }
}
