//! Decoded operand forms: Expression (primitive 0x02), BHAV calls and the primitives that
//! have a description in [`crate::prims`]. Other primitives' operands are raw bytes.
//!
//! A decoded form is only used when encoding it reproduces the stored bytes, so decoders can
//! describe the common, canonical layout and leave unusual nodes to the raw form.

use std::fmt;

use plumb_resources::bhav::Node;

use crate::asm::AsmError;
use crate::cursor::Cursor;
use crate::owner::{DataRef, LITERAL};
use crate::prim::Prim;
use crate::prims;
use crate::symbols::Context;

pub const EXPRESSION: u16 = 0x02;

pub type Operands = [u8; 16];

/// Per operand byte, the bits a form doesn't read.
pub type Mask = [u8; 16];

fn word(ops: &Operands, at: usize) -> u16 {
    u16::from_le_bytes([ops[at], ops[at + 1]])
}

/// The operands of a node in the form the assembly prints them. Decoded forms carry the bits
/// their fields don't cover (`unused(b3: 0x20)`), so nodes with leftover bytes from an editor
/// keep their decoded form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    Raw(Operands),
    Expr(Expr, Unused),
    Call(CallArgs, Unused),
    Prim(Prim, Unused),
}

impl Form {
    /// Decodes a node's operands; `format` is the BHAV's format, which call decoding depends on.
    pub fn decode(node: &Node, format: u16) -> Self {
        let ops = &node.operands;
        let decoded = if node.opcode == EXPRESSION {
            Some(Self::Expr(Expr::decode(ops), Unused::default()))
        } else if node.opcode >= 0x100 {
            Some(Self::Call(CallArgs::decode(ops, format), Unused::default()))
        } else {
            prims::spec(node.opcode as u8)
                .map(|spec| Self::Prim(Prim::decode(spec, node.node_version, ops), Unused::default()))
        };
        match decoded {
            Some(mut form) => {
                let unused = take_unused(ops, &form.unused_mask());
                form.set_unused(unused);
                if form.encode() == *ops { form } else { Self::Raw(*ops) }
            }
            None => Self::Raw(*ops),
        }
    }

    pub fn encode(&self) -> Operands {
        match self {
            Self::Raw(ops) => *ops,
            Self::Expr(e, unused) => with_unused(e.encode(), &EXPR_UNUSED, unused),
            Self::Call(args, unused) => with_unused(args.encode(), &args.unused_mask(), unused),
            Self::Prim(p, unused) => with_unused(p.encode(), &p.unused_mask(), unused),
        }
    }

    /// The bits the form doesn't read; all of them for raw operands.
    pub fn unused_mask(&self) -> Mask {
        match self {
            Self::Raw(_) => [0xFF; 16],
            Self::Expr(..) => EXPR_UNUSED,
            Self::Call(args, _) => args.unused_mask(),
            Self::Prim(p, _) => p.unused_mask(),
        }
    }

    pub fn unused(&self) -> Unused {
        match self {
            Self::Raw(_) => Unused::default(),
            Self::Expr(_, u) | Self::Call(_, u) | Self::Prim(_, u) => *u,
        }
    }

    pub fn set_unused(&mut self, bytes: Unused) {
        if let Self::Expr(_, u) | Self::Call(_, u) | Self::Prim(_, u) = self {
            *u = bytes;
        }
    }
}

const fn mask_of(positions: &[usize]) -> Mask {
    let mut mask = [0; 16];
    let mut i = 0;
    while i < positions.len() {
        mask[positions[i]] = 0xFF;
        i += 1;
    }
    mask
}

/// Positions Expression never reads. Byte 4 may be a signedness flag (Sims 1); nothing in TS2
/// is known to read it.
pub const EXPR_UNUSED: Mask = mask_of(&[4, 8, 9, 10, 11, 12, 13, 14, 15]);

/// Operand bits outside a decoded form's fields, at their positions; zero elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unused(pub Operands);

impl Unused {
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&b| b == 0)
    }
}

/// `unused(b3: 0x20, b13: 0xFF)`: the non-zero bytes.
impl fmt::Display for Unused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let items: Vec<_> = (0..16)
            .filter(|&p| self.0[p] != 0)
            .map(|p| format!("b{p}: 0x{:02X}", self.0[p]))
            .collect();
        write!(f, "unused({})", items.join(", "))
    }
}

fn take_unused(ops: &Operands, mask: &Mask) -> Unused {
    Unused(std::array::from_fn(|p| ops[p] & mask[p]))
}

fn with_unused(mut ops: Operands, mask: &Mask, unused: &Unused) -> Operands {
    for p in 0..16 {
        ops[p] |= unused.0[p] & mask[p];
    }
    ops
}

/// Parses an `unused(bN: value, …)` clause for a form with these unused bits.
pub fn parse_unused(c: &mut Cursor, mask: &Mask) -> Result<Unused, AsmError> {
    c.expect_keyword("unused")?;
    c.expect("(")?;
    let mut unused = Unused::default();
    while !c.eat(")") {
        if !unused.is_empty() {
            c.expect(",")?;
        }
        c.skip_ws();
        let at = c.pos();
        let position = c
            .ident()
            .and_then(|id| id.strip_prefix('b'))
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|&p| p < 16)
            .ok_or_else(|| c.error_at(at, "expected an operand byte b0..b15"))?;
        c.expect(":")?;
        let value = c.u8()?;
        if value & !mask[position] != 0 {
            return Err(c.error_at(
                at,
                format!("a field covers bits 0x{:02X} of b{position}", !mask[position] & value),
            ));
        }
        if value == 0 || unused.0[position] != 0 {
            return Err(c.error_at(at, "give each byte once, and only non-zero ones"));
        }
        unused.0[position] = value;
    }
    Ok(unused)
}

/// An Expression operator (`b5`). [`ExprOp::Other`] keeps a code the game has no operator for,
/// which the node fails with error 1 ("Bad operator").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExprOp {
    Gt,
    Lt,
    Eq,
    Add,
    Sub,
    Assign,
    Mul,
    Div,
    HasFlag,
    SetFlag,
    ClearFlag,
    /// `++lhs < rhs`
    IncLt,
    Mod,
    And,
    Ge,
    Le,
    Ne,
    /// `--lhs > rhs`
    DecGt,
    Or,
    Xor,
    /// `lhs = abs(rhs)`
    Abs,
    /// `wide(lhs) = wide(rhs)`: Assign 32bit Value, two words each.
    Wide,
    Other(u8),
}

impl ExprOp {
    const BY_CODE: [ExprOp; 0x16] = [
        ExprOp::Gt,
        ExprOp::Lt,
        ExprOp::Eq,
        ExprOp::Add,
        ExprOp::Sub,
        ExprOp::Assign,
        ExprOp::Mul,
        ExprOp::Div,
        ExprOp::HasFlag,
        ExprOp::SetFlag,
        ExprOp::ClearFlag,
        ExprOp::IncLt,
        ExprOp::Mod,
        ExprOp::And,
        ExprOp::Ge,
        ExprOp::Le,
        ExprOp::Ne,
        ExprOp::DecGt,
        ExprOp::Or,
        ExprOp::Xor,
        ExprOp::Abs,
        ExprOp::Wide,
    ];

    pub fn from_code(code: u8) -> Self {
        Self::BY_CODE.get(code as usize).copied().unwrap_or(Self::Other(code))
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Other(c) => c,
            op => Self::BY_CODE.iter().position(|&o| o == op).unwrap_or_default() as u8,
        }
    }

    /// Whether the node only compares, exiting by the result and writing nothing.
    pub fn compares(self) -> bool {
        matches!(
            self,
            Self::Gt | Self::Lt | Self::Eq | Self::Ge | Self::Le | Self::Ne | Self::HasFlag
        )
    }

    /// The comparison that holds exactly when this one doesn't, for the six orderings.
    pub fn negated(self) -> Option<Self> {
        Some(match self {
            Self::Gt => Self::Le,
            Self::Lt => Self::Ge,
            Self::Eq => Self::Ne,
            Self::Ge => Self::Lt,
            Self::Le => Self::Gt,
            Self::Ne => Self::Eq,
            _ => return None,
        })
    }

    /// The infix spelling; the rest are written as methods or prefixes (see [`Expr::show`]).
    pub fn infix(self) -> Option<&'static str> {
        Some(match self {
            Self::Gt => ">",
            Self::Lt => "<",
            Self::Eq => "==",
            Self::Add => "+=",
            Self::Sub => "-=",
            Self::Assign => "=",
            Self::Mul => "*=",
            Self::Div => "/=",
            Self::Mod => "%=",
            Self::And => "&=",
            Self::Ge => ">=",
            Self::Le => "<=",
            Self::Ne => "!=",
            Self::Or => "|=",
            Self::Xor => "^=",
            _ => return None,
        })
    }

    /// The method spelling of the flag operators.
    pub fn method(self) -> Option<&'static str> {
        Some(match self {
            Self::HasFlag => "has_flag",
            Self::SetFlag => "set_flag",
            Self::ClearFlag => "clear_flag",
            _ => return None,
        })
    }

    /// Every operator the game has, in code order.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::BY_CODE.into_iter()
    }
}

/// Expression: `lhs op rhs`. Operand layout: lhs value `w0`, rhs value `w2`, byte 4 unread,
/// operator `b5`, lhs owner `b6`, rhs owner `b7`; bytes 8–15 unused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expr {
    pub lhs: DataRef,
    pub op: ExprOp,
    pub rhs: DataRef,
}

impl Expr {
    pub fn decode(ops: &Operands) -> Self {
        Self {
            lhs: DataRef::new(ops[6], word(ops, 0)),
            op: ExprOp::from_code(ops[5]),
            rhs: DataRef::new(ops[7], word(ops, 2)),
        }
    }

    pub fn encode(&self) -> Operands {
        let mut ops = [0; 16];
        ops[0..2].copy_from_slice(&self.lhs.value.to_le_bytes());
        ops[2..4].copy_from_slice(&self.rhs.value.to_le_bytes());
        ops[5] = self.op.code();
        ops[6] = self.lhs.owner;
        ops[7] = self.rhs.owner;
        ops
    }

    pub fn parse(c: &mut Cursor) -> Result<Self, AsmError> {
        let expr = |lhs, op, rhs| Ok(Self { lhs, op, rhs });
        if c.eat("++") {
            let lhs = DataRef::parse(c)?;
            c.expect("<")?;
            return expr(lhs, ExprOp::IncLt, DataRef::parse(c)?);
        }
        if c.eat("--") {
            let lhs = DataRef::parse(c)?;
            c.expect(">")?;
            return expr(lhs, ExprOp::DecGt, DataRef::parse(c)?);
        }
        if c.eat_keyword("wide") {
            let lhs = parenthesized(c)?;
            c.expect("=")?;
            c.expect_keyword("wide")?;
            return expr(lhs, ExprOp::Wide, parenthesized(c)?);
        }
        let lhs = DataRef::parse(c)?;
        if c.eat(".") {
            let name = c
                .ident()
                .ok_or_else(|| c.error("expected has_flag, set_flag or clear_flag"))?;
            let op = ExprOp::all()
                .find(|o| o.method() == Some(name))
                .ok_or_else(|| c.error("expected has_flag, set_flag or clear_flag"))?;
            c.expect("(")?;
            let flag = match (lhs.flag_names(), c.peek_ident()) {
                (Some(names), Some(name)) => names.iter().find(|(_, n)| *n == name).map(|(v, _)| *v as u16),
                _ => None,
            };
            // A flag name stands alone; anything longer is a value (`table[1]`).
            let at = c.pos();
            let flag = flag.filter(|_| {
                c.ident();
                let alone = c.peek() == Some(')');
                c.set_pos(at);
                alone
            });
            let rhs = match flag {
                Some(v) => {
                    c.ident();
                    DataRef::new(LITERAL, v)
                }
                None => DataRef::parse(c)?,
            };
            c.expect(")")?;
            return expr(lhs, op, rhs);
        }
        if c.eat_keyword("op") {
            c.expect("(")?;
            let op = ExprOp::from_code(c.u8()?);
            c.expect(")")?;
            return expr(lhs, op, DataRef::parse(c)?);
        }
        // Longest spelling first, so `=` doesn't match the start of `==`.
        let mut ops: Vec<_> = ExprOp::all().filter_map(|o| Some((o, o.infix()?))).collect();
        ops.sort_by_key(|(_, s)| std::cmp::Reverse(s.len()));
        let (op, _) = ops
            .into_iter()
            .find(|(_, s)| c.eat(s))
            .ok_or_else(|| c.error("expected an operator"))?;
        if op == ExprOp::Assign && c.eat_keyword("abs") {
            return expr(lhs, ExprOp::Abs, parenthesized(c)?);
        }
        expr(lhs, op, DataRef::parse(c)?)
    }
}

fn parenthesized(c: &mut Cursor) -> Result<DataRef, AsmError> {
    c.expect("(")?;
    let r = DataRef::parse(c)?;
    c.expect(")")?;
    Ok(r)
}

impl Expr {
    /// The spelling, with the names `cx` gives.
    pub fn show(&self, cx: Context) -> String {
        let Self { lhs, op, rhs } = self;
        let flag = lhs
            .flag_names()
            .filter(|_| rhs.owner == LITERAL)
            .and_then(|names| names.iter().find(|(v, _)| *v == rhs.value as u32));
        let (l, r) = (lhs.show(cx), rhs.show(cx));
        if let Some(s) = op.infix() {
            return format!("{l} {s} {r}");
        }
        if let Some(m) = op.method() {
            return match flag {
                Some((_, name)) => format!("{l}.{m}({name})"),
                None => format!("{l}.{m}({r})"),
            };
        }
        match *op {
            ExprOp::IncLt => format!("++{l} < {r}"),
            ExprOp::DecGt => format!("--{l} > {r}"),
            ExprOp::Abs => format!("{l} = abs({r})"),
            ExprOp::Wide => format!("wide({l}) = wide({r})"),
            op => format!("{l} op(0x{:02X}) {r}", op.code()),
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.show(Context::empty()))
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

    /// Bits the mode doesn't read. The interpreter reads byte 12 in every mode except temps,
    /// so it is never unused there.
    pub fn unused_mask(&self) -> Mask {
        match self {
            Self::Temps => mask_of(&[8, 9, 10, 11, 12, 13, 14, 15]),
            Self::Params => mask_of(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15]),
            Self::Values(_) => mask_of(&[13, 14, 15]),
            Self::Literals(_) => [0; 16],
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

impl CallArgs {
    /// The spelling, with the names `cx` gives.
    pub fn show(&self, cx: Context) -> String {
        let list = |items: Vec<String>| format!("({})", items.join(", "));
        match self {
            Self::Temps => "temps".to_owned(),
            Self::Params => "params".to_owned(),
            Self::Values(args) => list(args.iter().map(|a| a.show(cx)).collect()),
            Self::Literals(args) => format!(
                "literals{}",
                list(args.iter().map(|a| (*a as i16).to_string()).collect())
            ),
        }
    }
}

impl fmt::Display for CallArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.show(Context::empty()))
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
        for code in 0..=0xFF {
            let op = ExprOp::from_code(code);
            assert_eq!(op.code(), code);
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
            op: ExprOp::from_code(op),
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
