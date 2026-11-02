//! Decoded operand forms: Expression (primitive 0x02) and BHAV calls. Other primitives'
//! operands are raw bytes until they get a decoder.
//!
//! A decoded form is only used when encoding it reproduces the stored bytes, so decoders can
//! describe the common, canonical layout and leave unusual nodes to the raw form.

use std::fmt;

use ts2_resources::bhav::Node;

use crate::asm::AsmError;
use crate::cursor::Cursor;
use crate::owner::DataRef;

pub const EXPRESSION: u16 = 0x02;

pub type Operands = [u8; 16];

fn word(ops: &Operands, at: usize) -> u16 {
    u16::from_le_bytes([ops[at], ops[at + 1]])
}

/// The operands of a node in the form the assembly prints them. Decoded forms carry the bytes
/// at positions their operands don't use (`unused [..]`, trailing zeros trimmed), so nodes with
/// leftover bytes from an editor keep their decoded form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    Raw(Operands),
    Expr(Expr, Vec<u8>),
    Call(CallArgs, Vec<u8>),
}

impl Form {
    /// Decodes a node's operands; `format` is the BHAV's format, which call decoding depends on.
    pub fn decode(node: &Node, format: u16) -> Self {
        let ops = &node.operands;
        let decoded = if node.opcode == EXPRESSION {
            Some(Self::Expr(Expr::decode(ops), take_unused(ops, EXPR_UNUSED)))
        } else if node.opcode >= 0x100 {
            let args = CallArgs::decode(ops, format);
            let unused = take_unused(ops, args.unused_positions());
            Some(Self::Call(args, unused))
        } else {
            None
        };
        match decoded {
            Some(form) if form.encode() == *ops => form,
            _ => Self::Raw(*ops),
        }
    }

    pub fn encode(&self) -> Operands {
        match self {
            Self::Raw(ops) => *ops,
            Self::Expr(e, unused) => with_unused(e.encode(), EXPR_UNUSED, unused),
            Self::Call(args, unused) => with_unused(args.encode(), args.unused_positions(), unused),
        }
    }
}

/// Positions Expression never reads. Byte 4 may be a signedness flag (Sims 1); nothing in TS2
/// is known to read it.
pub const EXPR_UNUSED: &[usize] = &[4, 8, 9, 10, 11, 12, 13, 14, 15];

fn take_unused(ops: &Operands, positions: &[usize]) -> Vec<u8> {
    let mut bytes: Vec<_> = positions.iter().map(|&p| ops[p]).collect();
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    bytes
}

fn with_unused(mut ops: Operands, positions: &[usize], unused: &[u8]) -> Operands {
    for (&p, &b) in positions.iter().zip(unused) {
        ops[p] = b;
    }
    ops
}

/// Parses an optional `unused [..]` clause for a form with these unused positions.
pub fn parse_unused(c: &mut Cursor, positions: &[usize]) -> Result<Vec<u8>, AsmError> {
    if !c.eat_keyword("unused") {
        return Ok(Vec::new());
    }
    c.skip_ws();
    let at = c.pos();
    let bytes = c.bytes()?;
    if bytes.len() > positions.len() {
        return Err(c.error_at(at, format!("this form has {} unused bytes", positions.len())));
    }
    Ok(bytes)
}

/// Expression: `lhs op rhs`. Operand layout: lhs value `w0`, rhs value `w2`, byte 4 unread,
/// operator `b5`, lhs owner `b6`, rhs owner `b7`; bytes 8–15 unused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expr {
    pub lhs: DataRef,
    pub op: u8,
    pub rhs: DataRef,
}

/// Infix operators by operator code; the rest are written as methods or prefixes (see Display).
const INFIX: &[(u8, &str)] = &[
    (0x00, ">"),
    (0x01, "<"),
    (0x02, "=="),
    (0x03, "+="),
    (0x04, "-="),
    (0x05, "="),
    (0x06, "*="),
    (0x07, "/="),
    (0x0C, "%="),
    (0x0D, "&="),
    (0x0E, ">="),
    (0x0F, "<="),
    (0x10, "!="),
    (0x12, "|="),
    (0x13, "^="),
];

const METHODS: &[(u8, &str)] = &[(0x08, "has_flag"), (0x09, "set_flag"), (0x0A, "clear_flag")];

const INC_LT: u8 = 0x0B;
const DEC_GT: u8 = 0x11;
const ABS: u8 = 0x14;
const ASSIGN: u8 = 0x05;
const WIDE: u8 = 0x15;

impl Expr {
    pub fn decode(ops: &Operands) -> Self {
        Self {
            lhs: DataRef::new(ops[6], word(ops, 0)),
            op: ops[5],
            rhs: DataRef::new(ops[7], word(ops, 2)),
        }
    }

    pub fn encode(&self) -> Operands {
        let mut ops = [0; 16];
        ops[0..2].copy_from_slice(&self.lhs.value.to_le_bytes());
        ops[2..4].copy_from_slice(&self.rhs.value.to_le_bytes());
        ops[5] = self.op;
        ops[6] = self.lhs.owner;
        ops[7] = self.rhs.owner;
        ops
    }

    pub fn parse(c: &mut Cursor) -> Result<Self, AsmError> {
        let expr = |lhs, op, rhs| Ok(Self { lhs, op, rhs });
        if c.eat("++") {
            let lhs = DataRef::parse(c)?;
            c.expect("<")?;
            return expr(lhs, INC_LT, DataRef::parse(c)?);
        }
        if c.eat("--") {
            let lhs = DataRef::parse(c)?;
            c.expect(">")?;
            return expr(lhs, DEC_GT, DataRef::parse(c)?);
        }
        if c.eat_keyword("wide") {
            let lhs = parenthesized(c)?;
            c.expect("=")?;
            c.expect_keyword("wide")?;
            return expr(lhs, WIDE, parenthesized(c)?);
        }
        let lhs = DataRef::parse(c)?;
        if c.eat(".") {
            let name = c
                .ident()
                .ok_or_else(|| c.error("expected has_flag, set_flag or clear_flag"))?;
            let (op, _) = METHODS
                .iter()
                .find(|(_, m)| *m == name)
                .ok_or_else(|| c.error("expected has_flag, set_flag or clear_flag"))?;
            return expr(lhs, *op, parenthesized(c)?);
        }
        if c.eat_keyword("op") {
            c.expect("(")?;
            let op = c.u8()?;
            c.expect(")")?;
            return expr(lhs, op, DataRef::parse(c)?);
        }
        // Longest spelling first, so `=` doesn't match the start of `==`.
        let mut ops: Vec<_> = INFIX.to_vec();
        ops.sort_by_key(|(_, s)| std::cmp::Reverse(s.len()));
        let (op, _) = ops
            .iter()
            .find(|(_, s)| c.eat(s))
            .ok_or_else(|| c.error("expected an operator"))?;
        if *op == ASSIGN && c.eat_keyword("abs") {
            return expr(lhs, ABS, parenthesized(c)?);
        }
        expr(lhs, *op, DataRef::parse(c)?)
    }
}

fn parenthesized(c: &mut Cursor) -> Result<DataRef, AsmError> {
    c.expect("(")?;
    let r = DataRef::parse(c)?;
    c.expect(")")?;
    Ok(r)
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { lhs, op, rhs } = self;
        if let Some((_, s)) = INFIX.iter().find(|(o, _)| o == op) {
            return write!(f, "{lhs} {s} {rhs}");
        }
        if let Some((_, m)) = METHODS.iter().find(|(o, _)| o == op) {
            return write!(f, "{lhs}.{m}({rhs})");
        }
        match *op {
            INC_LT => write!(f, "++{lhs} < {rhs}"),
            DEC_GT => write!(f, "--{lhs} > {rhs}"),
            ABS => write!(f, "{lhs} = abs({rhs})"),
            WIDE => write!(f, "wide({lhs}) = wide({rhs})"),
            op => write!(f, "{lhs} op(0x{op:02X}) {rhs}"),
        }
    }
}

/// How a call passes arguments, as the interpreter selects it from the operands
/// (`docs/research/r3-vm-runtime.md`, "Calls and arguments").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallMode {
    Temps,
    Values,
    Params,
    Literals,
}

impl CallMode {
    pub fn of(ops: &Operands, format: u16) -> Self {
        if ops[..8].iter().all(|&b| b == 0xFF) {
            return Self::Temps;
        }
        if format >= 0x8003 {
            let flags = ops[12];
            if flags & 1 == 1 && flags != 0xFF {
                return Self::Values;
            }
            if flags & 3 == 2 {
                return Self::Params;
            }
        }
        Self::Literals
    }
}

impl fmt::Display for CallMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Temps => "temps",
            Self::Values => "values",
            Self::Params => "params",
            Self::Literals => "literals",
        })
    }
}

/// Arguments of a BHAV call. Trailing zero arguments are omitted when printing and filled in
/// when encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallArgs {
    /// `temps`: the callee's parameters are the caller's temps. Bytes 0–7 are `FF`.
    Temps,
    /// `params`: the caller's parameters are passed on. Byte 12 is 2.
    Params,
    /// `(a, b, …)`: up to 4 data-owner values as owner/value triples at bytes 0, 3, 6, 9.
    /// Byte 12 is 1.
    Values(Vec<DataRef>),
    /// `literals(a, b, …)`: up to 8 signed words.
    Literals(Vec<u16>),
}

impl CallArgs {
    pub fn decode(ops: &Operands, format: u16) -> Self {
        match CallMode::of(ops, format) {
            CallMode::Temps => Self::Temps,
            CallMode::Params => Self::Params,
            CallMode::Values => {
                let mut args: Vec<_> = (0..4).map(|i| DataRef::new(ops[3 * i], word(ops, 3 * i + 1))).collect();
                while args.last() == Some(&DataRef::default()) {
                    args.pop();
                }
                Self::Values(args)
            }
            CallMode::Literals => {
                let mut args: Vec<_> = (0..8).map(|i| word(ops, 2 * i)).collect();
                while args.last() == Some(&0) {
                    args.pop();
                }
                Self::Literals(args)
            }
        }
    }

    /// Positions the mode doesn't read. The interpreter reads byte 12 in every mode except
    /// temps, so it is never unused there.
    pub fn unused_positions(&self) -> &'static [usize] {
        match self {
            Self::Temps => &[8, 9, 10, 11, 12, 13, 14, 15],
            Self::Params => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15],
            Self::Values(_) => &[13, 14, 15],
            Self::Literals(_) => &[],
        }
    }

    pub fn mode(&self) -> CallMode {
        match self {
            Self::Temps => CallMode::Temps,
            Self::Params => CallMode::Params,
            Self::Values(_) => CallMode::Values,
            Self::Literals(_) => CallMode::Literals,
        }
    }

    pub fn encode(&self) -> Operands {
        let mut ops = [0; 16];
        match self {
            Self::Temps => ops[..8].fill(0xFF),
            Self::Params => ops[12] = 2,
            Self::Values(args) => {
                for (i, a) in args.iter().enumerate() {
                    ops[3 * i] = a.owner;
                    ops[3 * i + 1..3 * i + 3].copy_from_slice(&a.value.to_le_bytes());
                }
                ops[12] = 1;
            }
            Self::Literals(args) => {
                for (i, a) in args.iter().enumerate() {
                    ops[2 * i..2 * i + 2].copy_from_slice(&a.to_le_bytes());
                }
            }
        }
        ops
    }

    pub fn parse(c: &mut Cursor) -> Result<Self, AsmError> {
        if c.eat_keyword("temps") {
            return Ok(Self::Temps);
        }
        if c.eat_keyword("params") {
            return Ok(Self::Params);
        }
        let literals = c.eat_keyword("literals");
        c.expect("(")?;
        let mut values = Vec::new();
        let mut words = Vec::new();
        let max = if literals { 8 } else { 4 };
        if !c.eat(")") {
            loop {
                if values.len() + words.len() == max {
                    return Err(c.error(format!("at most {max} arguments")));
                }
                if literals {
                    words.push(c.word()?);
                } else {
                    values.push(DataRef::parse(c)?);
                }
                if c.eat(")") {
                    break;
                }
                c.expect(",")?;
            }
        }
        Ok(if literals {
            Self::Literals(words)
        } else {
            Self::Values(values)
        })
    }
}

impl fmt::Display for CallArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |f: &mut fmt::Formatter<'_>, items: Vec<String>| write!(f, "({})", items.join(", "));
        match self {
            Self::Temps => f.write_str("temps"),
            Self::Params => f.write_str("params"),
            Self::Values(args) => list(f, args.iter().map(ToString::to_string).collect()),
            Self::Literals(args) => {
                f.write_str("literals")?;
                list(f, args.iter().map(|a| (*a as i16).to_string()).collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_expr(s: &str) -> Expr {
        let mut c = Cursor::new(s);
        let e = Expr::parse(&mut c).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert!(c.at_end(), "{s}: trailing input");
        e
    }

    #[test]
    fn every_operator_round_trips() {
        for op in 0..=0xFF {
            let e = Expr {
                lhs: DataRef::new(0x19, 2),
                op,
                rhs: DataRef::new(0x07, 0xFFFE),
            };
            let text = e.to_string();
            assert_eq!(parse_expr(&text), e, "{text}");
        }
    }

    #[test]
    fn expression_spellings() {
        let e = |op| Expr {
            lhs: DataRef::new(0x19, 0),
            op,
            rhs: DataRef::new(0x08, 1),
        };
        assert_eq!(e(0x05).to_string(), "local[0] = temp[1]");
        assert_eq!(e(0x02).to_string(), "local[0] == temp[1]");
        assert_eq!(e(0x08).to_string(), "local[0].has_flag(temp[1])");
        assert_eq!(e(0x0B).to_string(), "++local[0] < temp[1]");
        assert_eq!(e(0x14).to_string(), "local[0] = abs(temp[1])");
        assert_eq!(e(0x15).to_string(), "wide(local[0]) = wide(temp[1])");
        assert_eq!(e(0x16).to_string(), "local[0] op(0x16) temp[1]");
    }

    #[test]
    fn call_modes() {
        let mut ops = [0; 16];
        ops[..8].fill(0xFF);
        assert_eq!(CallMode::of(&ops, 0x8007), CallMode::Temps);
        let mut ops = [0; 16];
        ops[12] = 0xFF;
        assert_eq!(CallMode::of(&ops, 0x8007), CallMode::Literals);
        ops[12] = 3;
        assert_eq!(CallMode::of(&ops, 0x8007), CallMode::Values);
        assert_eq!(CallMode::of(&ops, 0x8002), CallMode::Literals);
        ops[12] = 6;
        assert_eq!(CallMode::of(&ops, 0x8007), CallMode::Params);
    }

    #[test]
    fn call_args_round_trip() {
        for text in [
            "temps",
            "params",
            "()",
            "(param[0], 5)",
            "literals()",
            "literals(1, -1, 0, 7)",
        ] {
            let mut c = Cursor::new(text);
            let args = CallArgs::parse(&mut c).unwrap();
            assert_eq!(args.to_string(), text);
            assert_eq!(CallArgs::decode(&args.encode(), 0x8009), args, "{text}");
        }
    }
}
