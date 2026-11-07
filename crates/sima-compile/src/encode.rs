//! Node expressions and assignments as node opcodes and operands.

use sima::ast::{Arg, ArgValue, Assign, CallArgs, Callee, Intrinsic, NodeExpr, Place};
use simantics_asm::cursor::Cursor;
use simantics_asm::mnemonic;
use simantics_asm::operands::{EXPRESSION, Expr, ExprOp, Operands};
use simantics_asm::owner::{DataRef, LITERAL, LOCAL};
use simantics_asm::prim::{Field, Kind, Prim, Value};
use simantics_asm::prims;

/// An encoded node, without its targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Op {
    pub opcode: u16,
    pub version: u8,
    pub operands: Operands,
}

/// The local slot of each variable.
pub type Slots<'a> = &'a [u16];

/// A place as the data owner it lowers to.
pub fn data(p: &Place, slots: Slots) -> DataRef {
    match *p {
        Place::Ref(r) => r,
        Place::Var(v) => DataRef::new(LOCAL, slots[v as usize]),
    }
}

pub fn assign(a: &Assign, slots: Slots) -> Op {
    expr(data(&a.lhs, slots), a.op, data(&a.rhs, slots))
}

fn expr(lhs: DataRef, op: ExprOp, rhs: DataRef) -> Op {
    Op {
        opcode: EXPRESSION,
        version: 0,
        operands: Expr { lhs, op, rhs }.encode(),
    }
}

/// Encodes a node expression; `tree` resolves a callee's name to its ID.
pub fn node(e: &NodeExpr, tree: &dyn Fn(&str) -> Option<u16>, slots: Slots) -> Result<Op, String> {
    match e {
        NodeExpr::Compare(c) => Ok(expr(data(&c.lhs, slots), c.op.code(), data(&c.rhs, slots))),
        NodeExpr::Method(m) => Ok(assign(m, slots)),
        NodeExpr::Call(c) => {
            let opcode = match &c.callee {
                Callee::Id(id) => *id,
                Callee::Name(n) => tree(n).ok_or_else(|| format!("no tree is named `{n}`"))?,
                Callee::Method { name, .. } => {
                    let d = c
                        .dynamic
                        .0
                        .as_ref()
                        .ok_or_else(|| format!("`{name}` isn't resolved to a node"))?;
                    return intrinsic(&sima::types::Types::method_node(d, &c.args), slots);
                }
            };
            if opcode < 0x100 {
                return Err(format!("0x{opcode:04X} is a primitive, not a tree"));
            }
            Ok(Op {
                opcode,
                version: 0,
                operands: call_args(&c.args, slots)?,
            })
        }
        NodeExpr::Intrinsic(i) => intrinsic(i, slots),
    }
}

/// The values encoding for up to four arguments, padded with literal 0; the literals encoding
/// for more, which must all be literals.
fn call_args(args: &CallArgs, slots: Slots) -> Result<Operands, String> {
    let mut ops = [0; 16];
    match args {
        CallArgs::Temps => ops[..8].fill(0xFF),
        CallArgs::Params => ops[12] = 2,
        CallArgs::List(v) if v.len() <= 4 => {
            for i in 0..4 {
                let r = v.get(i).map_or(DataRef::new(LITERAL, 0), |p| data(p, slots));
                ops[3 * i] = r.owner;
                ops[3 * i + 1..3 * i + 3].copy_from_slice(&r.value.to_le_bytes());
            }
            ops[12] = 1;
        }
        CallArgs::List(v) if v.len() <= 8 => {
            for (i, r) in v.iter().map(|p| data(p, slots)).enumerate() {
                if r.owner != LITERAL {
                    return Err("a call with more than four arguments takes only literals".to_owned());
                }
                ops[2 * i..2 * i + 2].copy_from_slice(&r.value.to_le_bytes());
            }
        }
        CallArgs::List(_) => return Err("a call takes at most eight arguments".to_owned()),
    }
    Ok(ops)
}

fn intrinsic(i: &Intrinsic, slots: Slots) -> Result<Op, String> {
    let Some(out) = i.out else {
        return with_args(i, slots);
    };
    // The output goes to the field that is all the primitive changes, which the arguments leave
    // out.
    let name = &i.name;
    let opcode = mnemonic::opcode(name).ok_or_else(|| format!("`{name}` has no output to assign"))?;
    let spec = prims::spec(opcode).ok_or_else(|| format!("`{name}` has no description"))?;
    let version = simantics_asm::upgrade::newest(opcode as u16).max(spec.variants.last().map_or(0, |v| v.0));
    let named = |f: &str| {
        i.args
            .iter()
            .any(|a| matches!(a, Arg::Named(n, _) | Arg::Flag(n) if n == f))
    };
    for f in spec.fields(version) {
        if f.ignored
            || named(f.name)
            || !matches!(
                f.kind,
                Kind::Owner(..) | Kind::Choice(..) | Kind::Mode(..) | Kind::Fixed(..)
            )
        {
            continue;
        }
        let mut with = i.clone();
        with.out = None;
        with.args.push(Arg::Named(f.name.to_owned(), ArgValue::Place(out)));
        let Ok(op) = with_args(&with, slots) else { continue };
        let p = Prim::decode(spec, version, &op.operands);
        if simantics_ir::semantics::output_field(&p, &op.operands) == Some(f.name) {
            return Ok(op);
        }
    }
    Err(format!("`{name}` with these arguments changes more than one place"))
}

/// A primitive from its arguments alone.
fn with_args(i: &Intrinsic, slots: Slots) -> Result<Op, String> {
    match i.name.as_str() {
        "tutorial" => {
            return Ok(Op {
                opcode: 0x0A,
                version: 0,
                operands: [0; 16],
            });
        }
        "prim" => {
            let (Some(Arg::Positional(op)), Some(Arg::Bytes(b))) = (i.args.first(), i.args.get(1)) else {
                return Err("`prim` takes an opcode and operand bytes".to_owned());
            };
            let op = match op {
                ArgValue::Hex(n, _) => *n as i64,
                ArgValue::Int(n) => *n,
                _ => -1,
            };
            let op = u8::try_from(op).map_err(|_| "`prim` takes an opcode below 0x100".to_owned())?;
            if b.len() > 16 {
                return Err("at most 16 operand bytes".to_owned());
            }
            let mut operands = [0; 16];
            operands[..b.len()].copy_from_slice(b);
            return Ok(Op {
                opcode: op as u16,
                version: 0,
                operands,
            });
        }
        _ => {}
    }
    let name = &i.name;
    let opcode = mnemonic::opcode(name).ok_or_else(|| format!("no primitive is named `{name}`"))?;
    let spec = prims::spec(opcode).ok_or_else(|| format!("`{name}` has no description"))?;
    // The layout the game converts older nodes to.
    let version = simantics_asm::upgrade::newest(opcode as u16).max(spec.variants.last().map_or(0, |v| v.0));
    let fields = spec.fields(version);
    let mut values: Vec<Option<Value>> = Vec::with_capacity(fields.len());
    let mut given = vec![false; fields.len()];
    let mut unknown = Vec::new();
    for a in &i.args {
        let field = match a {
            Arg::Named(n, _) | Arg::Flag(n) => n,
            Arg::Unknown(bits) => {
                unknown.extend(bits.iter().copied());
                continue;
            }
            _ => return Err(format!("`{name}` takes named arguments")),
        };
        let k = fields
            .iter()
            .position(|f| f.name == field)
            .ok_or_else(|| format!("`{name}` has no argument `{field}`"))?;
        if given[k] {
            return Err(format!("`{field}` given twice"));
        }
        given[k] = true;
    }
    for f in fields {
        let arg = i.args.iter().find_map(|a| match a {
            Arg::Named(n, v) if n == f.name => Some(Some(v)),
            Arg::Flag(n) if n == f.name => Some(None),
            _ => None,
        });
        values.push(match arg {
            Some(Some(ArgValue::Ident(none))) if none == "none" && f.implied.is_some() => None,
            Some(v) => Some(value(f, v, slots).map_err(|e| format!("`{}`: {e}", f.name))?),
            // Left out: the value it is left out at, or absent.
            None => match (f.implied, f.default) {
                (Some(r), _) => Some(Value::Ref(r)),
                (_, Some(n)) => Some(Value::Num(n)),
                _ => None,
            },
        });
    }
    let prim = Prim { opcode, fields, values };
    let mut operands = prim.encode();
    // Every argument given must survive: a field another argument's value leaves out can't be
    // written.
    let decoded = Prim::decode(spec, version, &operands);
    for (k, f) in fields.iter().enumerate() {
        let (want, got) = (prim.values[k].as_ref(), decoded.values[k].as_ref());
        if given[k] && want != got && !(got.is_none() && want == Some(&Value::Flag(false))) {
            return Err(format!("`{}` doesn't apply with the other arguments given", f.name));
        }
    }
    let unread = prim.unused_mask();
    for (b, v) in unknown {
        if v & !unread[b as usize] != 0 {
            return Err(format!("`unknown(b{b}: 0x{v:02X})` overlaps a field"));
        }
        operands[b as usize] |= v;
    }
    Ok(Op {
        opcode: opcode as u16,
        version,
        operands,
    })
}

/// An argument's value for its field; `None` is a flag written by name.
fn value(f: &Field, v: Option<&ArgValue>, slots: Slots) -> Result<Value, String> {
    let Some(v) = v else {
        return match f.kind {
            Kind::Flag(..) => Ok(Value::Flag(true)),
            _ => Err("expected a value".to_owned()),
        };
    };
    let fits = |n: i64, l: simantics_asm::prim::Loc, signed: bool| -> Result<u32, String> {
        let w = l.width();
        let (min, max) = if signed {
            (-(1i64 << (w - 1)), (1i64 << w) - 1)
        } else {
            (0, (1i64 << w) - 1)
        };
        if (min..=max).contains(&n) {
            Ok((n as u32) & (((1u64 << w) - 1) as u32))
        } else {
            Err(format!("{n} doesn't fit"))
        }
    };
    Ok(match (f.kind, v) {
        (Kind::Num(l) | Kind::Hex(l), ArgValue::Int(n)) => Value::Num(fits(*n, l, false)?),
        (Kind::Num(l) | Kind::Hex(l), ArgValue::Hex(n, _)) => Value::Num(fits(*n as i64, l, false)?),
        (Kind::Signed(l), ArgValue::Int(n)) => Value::Num(fits(*n, l, true)?),
        (Kind::Scaled(l, den), ArgValue::Decimal(s) | ArgValue::Ident(s)) => {
            let n = Cursor::new(s).scaled(den as i64).map_err(|e| e.message)?;
            Value::Num(fits(n, l, true)?)
        }
        (Kind::Scaled(l, den), ArgValue::Int(n)) => Value::Num(fits(n * den as i64, l, true)?),
        (Kind::Enum(_, names), ArgValue::Ident(name)) => Value::Num(
            names
                .iter()
                .find(|(_, n)| n == name)
                .map(|(v, _)| *v)
                .ok_or_else(|| format!("no value is named `{name}`"))?,
        ),
        (Kind::Enum(l, _), ArgValue::Int(n)) => Value::Num(fits(*n, l, false)?),
        (Kind::Index1(_), ArgValue::Ident(none)) if none == "none" => Value::Num(0),
        (Kind::Index1(l), ArgValue::Int(n)) => Value::Num(fits(n + 1, l, false)?),
        (Kind::Owner(..) | Kind::Mode(..) | Kind::Choice(..), ArgValue::Place(p)) => Value::Ref(data(p, slots)),
        (Kind::Choice(..), ArgValue::Int(n)) => Value::Ref(DataRef::new(LITERAL, *n as u16)),
        (Kind::Fixed(owner, l), ArgValue::Place(p)) if data(p, slots).owner == owner => {
            Value::Num(fits(data(p, slots).value as i64, l, false)?)
        }
        (Kind::Fixed(owner, _), ArgValue::Place(_)) => {
            return Err(format!("takes {}", DataRef::new(owner, 0)));
        }
        (Kind::Args(max), ArgValue::List(v)) if v.len() <= max.len() => {
            Value::Refs(v.iter().map(|p| data(p, slots)).collect())
        }
        (Kind::Args(max), ArgValue::List(_)) => return Err(format!("at most {} values", max.len())),
        _ => return Err("a value of the wrong kind".to_owned()),
    })
}
