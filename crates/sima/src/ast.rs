//! The syntax tree of Sima's core language (`docs/sima-reference.md`), shared by the decompiler
//! and the parser; [`crate::print`] prints it in canonical form.
//!
//! Places are data-owner references, spelled as `.sasm` spells them, so the tree holds them as
//! [`DataRef`]s and the printer names them from a [`simantics_asm::Context`].

pub use simantics_asm::owner::DataRef;

/// A source file: functions in one group.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct File {
    pub functions: Vec<Function>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub header: Header,
    pub name: String,
    /// Whether `me` comes first in the signature: the function reads or writes Me's data.
    pub me: bool,
    /// One per argument slot; `None` is `_`.
    pub params: Vec<Option<String>>,
    pub body: Block,
}

impl Function {
    /// Drops the trailing notes, which print as comments and don't parse back.
    pub fn clear_notes(&mut self) {
        self.body.clear_notes();
    }
}

impl Block {
    fn clear_notes(&mut self) {
        for s in &mut self.stmts {
            match &mut s.kind {
                StmtKind::Eval(e, _) => e.clear_note(),
                StmtKind::Assert(c) | StmtKind::Return(c) => c.clear_notes(),
                StmtKind::If(c, a, b) => {
                    c.clear_notes();
                    a.clear_notes();
                    if let Some(b) = b {
                        b.clear_notes();
                    }
                }
                StmtKind::While(c, b) => {
                    c.clear_notes();
                    b.clear_notes();
                }
                StmtKind::Loop(b) => b.clear_notes(),
                _ => {}
            }
        }
        if let Some(c) = &mut self.tail {
            c.clear_notes();
        }
    }
}

impl Cond {
    fn clear_notes(&mut self) {
        match self {
            Self::Node(e) => e.clear_note(),
            Self::Not(c) => c.clear_notes(),
            Self::And(v) | Self::Or(v) => v.iter_mut().for_each(Self::clear_notes),
            Self::True | Self::False => {}
        }
    }
}

impl NodeExpr {
    fn clear_note(&mut self) {
        match self {
            Self::Call(c) => c.note = None,
            Self::Intrinsic(i) => i.note = None,
            _ => {}
        }
    }
}

/// `#[bhav(id, …)]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Header {
    pub id: Option<u16>,
    /// The BHAV's name in the game's 8-bit encoding, when it isn't the function's name.
    pub name: Option<Vec<u8>>,
    pub locals: u8,
    pub tree_type: u8,
    pub tree_version: u32,
    pub header_flag: u8,
    pub cache_flags: u8,
}

/// Statements, then optionally a condition the block returns.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Cond>,
}

impl Block {
    pub fn new(stmts: Vec<Stmt>) -> Self {
        Self { stmts, tail: None }
    }

    pub fn is_empty(&self) -> bool {
        self.stmts.is_empty() && self.tail.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    /// `'name:`, without the quote.
    pub label: Option<String>,
    pub kind: StmtKind,
}

impl Stmt {
    pub fn new(kind: StmtKind) -> Self {
        Self { label: None, kind }
    }
}

impl From<StmtKind> for Stmt {
    fn from(kind: StmtKind) -> Self {
        Self::new(kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtKind {
    /// An Expression node that assigns: `a = b;`, `a += b;`, `a.set_flag(n);`, ….
    Assign(Assign),
    /// A call or primitive as a statement.
    Eval(NodeExpr, OnFalse),
    Assert(Cond),
    If(Cond, Block, Option<Block>),
    Loop(Block),
    While(Cond, Block),
    Break(Option<String>),
    Continue(Option<String>),
    Goto(String),
    Return(Cond),
    /// `error();`: the Error exit.
    Error,
    /// `fall_off_end();`: a branch past the last node.
    FallOffEnd,
}

/// Where a statement's node goes on its false exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFalse {
    /// `f();`: the Error exit.
    Error,
    /// `f()?;`: return false.
    Return,
    /// `_ = e;`: on to the next statement.
    Ignore,
}

/// An assigning Expression node, by operator code: `0x05` is `=`, `0x09` `set_flag` and so on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assign {
    pub lhs: DataRef,
    pub op: u8,
    pub rhs: DataRef,
}

/// A condition over node expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    Node(NodeExpr),
    Not(Box<Cond>),
    And(Vec<Cond>),
    Or(Vec<Cond>),
    True,
    False,
}

impl Cond {
    /// The negation in canonical form: pushed down to the node expressions by De Morgan's
    /// laws, with comparisons flipped and double negations removed.
    pub fn negate(self) -> Self {
        match self {
            Self::Not(c) => *c,
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Node(NodeExpr::Compare(c)) => Self::Node(NodeExpr::Compare(c.negated())),
            Self::And(v) => Self::or(v.into_iter().map(Self::negate).collect()),
            Self::Or(v) => Self::and(v.into_iter().map(Self::negate).collect()),
            c => Self::Not(Box::new(c)),
        }
    }

    /// `a || b || …`, with nested `||` flattened.
    pub fn or(items: Vec<Self>) -> Self {
        let mut v = Vec::new();
        for c in items {
            match c {
                Self::Or(inner) => v.extend(inner),
                c => v.push(c),
            }
        }
        if v.len() == 1 { v.pop().unwrap() } else { Self::Or(v) }
    }

    /// `a && b && …`, with nested `&&` flattened.
    pub fn and(items: Vec<Self>) -> Self {
        let mut v = Vec::new();
        for c in items {
            match c {
                Self::And(inner) => v.extend(inner),
                c => v.push(c),
            }
        }
        if v.len() == 1 { v.pop().unwrap() } else { Self::And(v) }
    }
}

/// An expression that is exactly one node and exits true or false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeExpr {
    Compare(Compare),
    /// `a.has_flag(n)` (`0x08`), `a.inc_lt(b)` (`0x0B`), `a.dec_gt(b)` (`0x11`).
    Method(Assign),
    Call(Call),
    Intrinsic(Intrinsic),
}

impl NodeExpr {
    pub fn note(&self) -> Option<&str> {
        match self {
            Self::Call(c) => c.note.as_deref(),
            Self::Intrinsic(i) => i.note.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Gt,
    Lt,
    Eq,
    Ge,
    Le,
    Ne,
}

impl CmpOp {
    /// The Expression operator code.
    pub fn code(self) -> u8 {
        match self {
            Self::Gt => 0x00,
            Self::Lt => 0x01,
            Self::Eq => 0x02,
            Self::Ge => 0x0E,
            Self::Le => 0x0F,
            Self::Ne => 0x10,
        }
    }

    pub fn from_code(op: u8) -> Option<Self> {
        Some(match op {
            0x00 => Self::Gt,
            0x01 => Self::Lt,
            0x02 => Self::Eq,
            0x0E => Self::Ge,
            0x0F => Self::Le,
            0x10 => Self::Ne,
            _ => return None,
        })
    }

    pub fn negated(self) -> Self {
        match self {
            Self::Gt => Self::Le,
            Self::Lt => Self::Ge,
            Self::Eq => Self::Ne,
            Self::Ge => Self::Lt,
            Self::Le => Self::Gt,
            Self::Ne => Self::Eq,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Lt => "<",
            Self::Eq => "==",
            Self::Ge => ">=",
            Self::Le => "<=",
            Self::Ne => "!=",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compare {
    pub lhs: DataRef,
    pub op: CmpOp,
    pub rhs: DataRef,
}

impl Compare {
    pub fn negated(self) -> Self {
        Self {
            op: self.op.negated(),
            ..self
        }
    }
}

/// `@n17` and `await`, which a call or primitive may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks {
    pub anchor: Option<u32>,
    pub awaits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub marks: Marks,
    pub callee: Callee,
    pub args: CallArgs,
    /// A trailing comment: the callee's name when the call names it by ID.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
    Name(String),
    /// `bhav(0x2016)`.
    Id(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallArgs {
    /// `f(a, b, …)`.
    List(Vec<DataRef>),
    /// `f(..temps)`.
    Temps,
    /// `f(..params)`.
    Params,
}

/// A primitive, named by its `.sasm` mnemonic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intrinsic {
    pub marks: Marks,
    pub name: String,
    pub args: Vec<Arg>,
    /// A trailing comment: what a number refers to.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    /// `name: value`.
    Named(String, ArgValue),
    /// A set flag, by name.
    Flag(String),
    /// A positional value, as `prim(0xNN, …)` takes.
    Positional(ArgValue),
    /// `[0x01, …]`: raw operand bytes.
    Bytes(Vec<u8>),
    /// `unknown(b3: 0x04, …)`: operand bits no field covers that the handler reads.
    Unknown(Vec<(u8, u8)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgValue {
    Int(i64),
    /// A hexadecimal number with at least this many digits.
    Hex(u32, usize),
    /// A fractional value, as text: `0.5`, `-1.25`.
    Decimal(String),
    /// A named value of the field, or `none`.
    Ident(String),
    Place(DataRef),
    List(Vec<DataRef>),
}

/// A fixed-point value as decimal text: `v` over `den`, e.g. `0.5` or `-1.25`.
pub fn decimal(v: i64, den: u32) -> String {
    let den = den as u64;
    let mut s = format!("{}{}", if v < 0 { "-" } else { "" }, v.unsigned_abs() / den);
    let mut frac = v.unsigned_abs() % den;
    if frac != 0 {
        s.push('.');
        while frac != 0 {
            frac *= 10;
            s.push(char::from(b'0' + (frac / den) as u8));
            frac %= den;
        }
    }
    s
}
