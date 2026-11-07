//! The syntax tree of Sima's core language (`docs/sima-reference.md`), shared by the decompiler
//! and the parser; [`crate::print`] prints it in canonical form.
//!
//! Places are data-owner references, spelled as `.sasm` spells them, so the tree holds them as
//! [`DataRef`]s and the printer names them from a [`simantics_asm::Context`], or variables.

pub use simantics_asm::disasm::PrimRef;
pub use simantics_asm::operands::ExprOp;
pub use simantics_asm::owner::DataRef;

/// A source file: functions in one group.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct File {
    pub functions: Vec<Function>,
    /// The lines after the last function: comments, and empty strings for blank lines.
    pub comments: Meta<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub header: Header,
    pub name: String,
    /// Whether `me` comes first in the signature: the function reads or writes Me's data.
    pub me: bool,
    /// One per argument slot; `None` is `_`.
    pub params: Vec<Option<String>>,
    /// The parameters' types, one per parameter; `None` is `i16`.
    pub param_types: Vec<Option<Type>>,
    /// `me`'s type, when it has one.
    pub me_type: Option<Type>,
    /// The variables `let` declares, in the order of their `let`s.
    pub vars: Vec<Var>,
    /// `-> T` or `-> Option<T>` with the results in temps; `None` is `-> bool`.
    pub results: Option<Results>,
    pub body: Block,
    pub comments: Aside<FunctionComments>,
}

/// The comments written around a function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FunctionComments {
    /// The lines above its attributes.
    pub before: Vec<String>,
    /// A comment after its `#[bhav(…)]`.
    pub attribute: Option<String>,
    /// A comment after its `}`.
    pub after: Option<String>,
}

/// A type as written: `i16`, `Channel`, `Option<Channel>`, `(Like, Channel)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Type {
    Name(String),
    Option(Box<Type>),
    Tuple(Vec<Type>),
}

impl Type {
    pub fn i16() -> Self {
        Self::Name("i16".to_owned())
    }

    pub fn is_bool(&self) -> bool {
        matches!(self, Self::Name(n) if n == "bool")
    }

    /// The type as the syntax tree holds it: `None` for `i16`.
    pub fn stored(self) -> Option<Self> {
        (self != Self::i16()).then_some(self)
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Name(n) => f.write_str(n),
            Self::Option(t) => write!(f, "Option<{t}>"),
            Self::Tuple(items) => {
                f.write_str("(")?;
                for (i, t) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{t}")?;
                }
                f.write_str(")")
            }
        }
    }
}

/// What a function returns in temps: one `i16` per temp, `Option` when false is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results {
    /// The temps, in order: `0, 1, …` unless `#[results(…)]` says otherwise.
    pub temps: Vec<u16>,
    pub option: bool,
    /// One per result; `None` is `i16`.
    pub types: Vec<Option<Type>>,
}

impl Results {
    /// Whether the temps are `0, 1, …`, which needs no `#[results(…)]`.
    pub fn in_order(&self) -> bool {
        self.temps.iter().enumerate().all(|(i, &t)| usize::from(t) == i)
    }
}

/// A variable: an `i16` in a local slot the compiler picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var {
    pub name: String,
    pub mutable: bool,
    /// `#[slot(n)]`.
    pub slot: Option<u16>,
    /// `let x: T`; `None` is `i16`.
    pub ty: Option<Type>,
    /// The def–use web it decompiles: the slot, and where the web is first defined.
    pub web: Meta<Option<(u16, DefSite)>>,
}

/// Where a variable's def–use web is first defined: on entry (the caller's value, or a
/// local's zero), or at its lowest defining node. With the slot, it is the variable's address
/// (`local[0]@n4`, `local[3]@entry`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DefSite {
    Entry,
    Node(u16),
}

/// Where a value lives: a data owner, or a variable by its index in [`Function::vars`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Ref(DataRef),
    Var(u16),
}

impl From<DataRef> for Place {
    fn from(r: DataRef) -> Self {
        Self::Ref(r)
    }
}

impl Place {
    pub fn data_ref(self) -> Option<DataRef> {
        match self {
            Self::Ref(r) => Some(r),
            Self::Var(_) => None,
        }
    }
}

/// Data that travels with the tree without being part of it: equality ignores it, so a tree
/// printed and parsed back equals the one printed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Meta<T>(pub T);

impl<T> PartialEq for Meta<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> Eq for Meta<T> {}

/// Comments a tree carries: equality ignores them, like [`Meta`], and a tree without them holds
/// no more than a pointer for them. They read as empty until written to.
#[derive(Debug, Clone, Default)]
pub struct Aside<T>(Option<Box<T>>);

impl<T> Aside<T> {
    pub fn new(t: T) -> Self {
        Self(Some(Box::new(t)))
    }
}

impl<T> PartialEq for Aside<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> Eq for Aside<T> {}

macro_rules! aside {
    ($t:ty, $empty:expr) => {
        impl std::ops::Deref for Aside<$t> {
            type Target = $t;

            fn deref(&self) -> &$t {
                static EMPTY: $t = $empty;
                self.0.as_deref().unwrap_or(&EMPTY)
            }
        }

        impl std::ops::DerefMut for Aside<$t> {
            fn deref_mut(&mut self) -> &mut $t {
                self.0.get_or_insert_with(Default::default)
            }
        }
    };
}

aside!(
    Comments,
    Comments {
        before: Vec::new(),
        after: None,
        pieces: Vec::new(),
    }
);
aside!(
    BlockComments,
    BlockComments {
        head: Vec::new(),
        open: None,
        tail: Comments {
            before: Vec::new(),
            after: None,
            pieces: Vec::new(),
        },
        end: Vec::new(),
        close: None,
    }
);
aside!(
    FunctionComments,
    FunctionComments {
        before: Vec::new(),
        attribute: None,
        after: None,
    }
);

/// Where a node expression comes from: the node it decompiles, or the source text it was parsed
/// from, as byte offsets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Origin {
    pub node: Option<u16>,
    pub span: Option<(u32, u32)>,
}

impl Origin {
    pub fn node(node: u16) -> Meta<Self> {
        Meta(Self {
            node: Some(node),
            span: None,
        })
    }

    pub fn span(start: usize, end: usize) -> Meta<Self> {
        Meta(Self {
            node: None,
            span: Some((start as u32, end as u32)),
        })
    }
}

impl Function {
    /// The origin of every node expression, in source order.
    pub fn origins(&self) -> Vec<Origin> {
        let mut out = Vec::new();
        self.body.origins(&mut out);
        out
    }
}

impl Block {
    /// The origins of its node expressions, in order.
    pub fn origins(&self, out: &mut Vec<Origin>) {
        for s in &self.stmts {
            match &s.kind {
                StmtKind::Assign(a) | StmtKind::Let(_, Some(a)) => out.push(a.at.0),
                StmtKind::Eval(e, _) => out.push(e.origin()),
                StmtKind::LetPrim(_, i) => out.push(i.at.0),
                StmtKind::Assert(c) | StmtKind::Return(c) => c.origins(out),
                StmtKind::If(c, a, b) => {
                    c.origins(out);
                    a.origins(out);
                    if let Some(b) = b {
                        b.origins(out);
                    }
                }
                StmtKind::While(c, b) => {
                    c.origins(out);
                    b.origins(out);
                }
                StmtKind::Loop(b) | StmtKind::Block(b) => b.origins(out),
                StmtKind::LetCall(l) => {
                    out.push(l.call.origin());
                    out.extend(l.binds.iter().filter(|b| b.var.is_some()).map(|b| b.at.0));
                    match &l.otherwise {
                        Otherwise::Else(b) | Otherwise::IfLet(b, None) => b.origins(out),
                        Otherwise::IfLet(a, Some(b)) => {
                            a.origins(out);
                            b.origins(out);
                        }
                        Otherwise::Error | Otherwise::Return => {}
                    }
                }
                StmtKind::For(f) => {
                    out.push(f.init.at.0);
                    out.push(f.search.origin());
                    f.body.origins(out);
                }
                StmtKind::Match(_, arms, other) => {
                    for a in arms {
                        out.extend(a.pats.iter().map(|p| p.at.0));
                        a.body.origins(out);
                    }
                    if let Some(b) = other {
                        b.origins(out);
                    }
                }
                _ => {}
            }
        }
        if let Some(c) = &self.tail {
            c.origins(out);
        }
    }
}

impl Block {
    /// Calls `f` on every place, with the origin of the node expression it is in.
    pub fn visit_places(&mut self, f: &mut dyn FnMut(Origin, &mut Place)) {
        for s in &mut self.stmts {
            match &mut s.kind {
                StmtKind::Assign(a) | StmtKind::Let(_, Some(a)) => a.visit_places(f),
                StmtKind::Eval(e, _) => e.visit_places(f),
                StmtKind::LetPrim(_, i) => i.visit_places(f),
                StmtKind::Assert(c) | StmtKind::Return(c) => c.visit_places(f),
                StmtKind::If(c, a, b) => {
                    c.visit_places(f);
                    a.visit_places(f);
                    if let Some(b) = b {
                        b.visit_places(f);
                    }
                }
                StmtKind::While(c, b) => {
                    c.visit_places(f);
                    b.visit_places(f);
                }
                StmtKind::Loop(b) | StmtKind::Block(b) => b.visit_places(f),
                StmtKind::LetCall(l) => {
                    l.call.visit_places(f);
                    for b in &mut l.binds {
                        if let Some(v) = &mut b.var {
                            let mut p = Place::Var(*v);
                            f(b.at.0, &mut p);
                            if let Place::Var(n) = p {
                                *v = n;
                            }
                        }
                    }
                    match &mut l.otherwise {
                        Otherwise::Else(b) | Otherwise::IfLet(b, None) => b.visit_places(f),
                        Otherwise::IfLet(a, Some(b)) => {
                            a.visit_places(f);
                            b.visit_places(f);
                        }
                        Otherwise::Error | Otherwise::Return => {}
                    }
                }
                StmtKind::For(fr) => {
                    fr.init.visit_places(f);
                    fr.search.visit_places(f);
                    fr.body.visit_places(f);
                }
                StmtKind::Match(x, arms, other) => {
                    let at = arms
                        .first()
                        .and_then(|a| a.pats.first())
                        .map(|p| p.at.0)
                        .unwrap_or_default();
                    f(at, x);
                    for a in arms {
                        for p in &mut a.pats {
                            f(p.at.0, &mut p.lhs);
                            f(p.at.0, &mut p.rhs);
                        }
                        a.body.visit_places(f);
                    }
                    if let Some(b) = other {
                        b.visit_places(f);
                    }
                }
                _ => {}
            }
        }
        if let Some(c) = &mut self.tail {
            c.visit_places(f);
        }
    }
}

impl Assign {
    fn visit_places(&mut self, f: &mut dyn FnMut(Origin, &mut Place)) {
        f(self.at.0, &mut self.lhs);
        f(self.at.0, &mut self.rhs);
    }
}

impl NodeExpr {
    pub fn visit_places(&mut self, f: &mut dyn FnMut(Origin, &mut Place)) {
        let at = self.origin();
        match self {
            Self::Compare(c) => {
                f(at, &mut c.lhs);
                f(at, &mut c.rhs);
            }
            Self::Method(m) => m.visit_places(f),
            Self::Call(c) => {
                if let CallArgs::List(v) = &mut c.args {
                    v.iter_mut().for_each(|p| f(at, p));
                }
            }
            Self::Intrinsic(i) => i.visit_places(f),
        }
    }
}

impl Cond {
    pub fn visit_places(&mut self, f: &mut dyn FnMut(Origin, &mut Place)) {
        match self {
            Self::Node(e) => e.visit_places(f),
            Self::Not(c) => c.visit_places(f),
            Self::And(v) | Self::Or(v) => v.iter_mut().for_each(|c| c.visit_places(f)),
            Self::Values(v) => {
                for a in v {
                    f(a.at.0, &mut a.lhs);
                    f(a.at.0, &mut a.rhs);
                }
            }
            Self::Chance(c) => {
                c.random.visit_places(f);
                f(c.cmp.at.0, &mut c.cmp.lhs);
                f(c.cmp.at.0, &mut c.cmp.rhs);
            }
            Self::True | Self::False => {}
        }
    }

    /// The origins of its node expressions, in order.
    pub fn origins(&self, out: &mut Vec<Origin>) {
        match self {
            Self::Node(e) => out.push(e.origin()),
            Self::Not(c) => c.origins(out),
            Self::And(v) | Self::Or(v) => v.iter().for_each(|c| c.origins(out)),
            Self::Values(v) => out.extend(v.iter().map(|a| a.at.0)),
            Self::Chance(c) => out.extend([c.random.at.0, c.cmp.at.0]),
            Self::True | Self::False => {}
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
    pub comments: Aside<BlockComments>,
}

impl Block {
    pub fn new(stmts: Vec<Stmt>) -> Self {
        Self {
            stmts,
            tail: None,
            comments: Aside::default(),
        }
    }

    /// A block of `stmts` and `tail`, without comments.
    pub fn with_tail(stmts: Vec<Stmt>, tail: Option<Cond>) -> Self {
        Self {
            stmts,
            tail,
            comments: Aside::default(),
        }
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
    pub comments: Aside<Comments>,
}

impl Stmt {
    pub fn new(kind: StmtKind) -> Self {
        Self::labelled(None, kind)
    }

    pub fn labelled(label: Option<String>, kind: StmtKind) -> Self {
        Self {
            label,
            kind,
            comments: Aside::default(),
        }
    }
}

/// The comments written around a statement or function, which a printout keeps where they
/// were.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comments {
    /// The lines above it: each a comment as written, from its `//` or `/*`, or an empty string
    /// for a blank line.
    pub before: Vec<String>,
    /// A comment after it on its last line.
    pub after: Option<String>,
    /// Comments after pieces of its condition, which print a piece a line: the piece's index
    /// among those its top-level `||` or `&&` joins, and the comment.
    pub pieces: Vec<(usize, String)>,
}

impl Comments {
    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.after.is_none() && self.pieces.is_empty()
    }
}

/// The comments written inside a block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockComments {
    /// A `match` arm's: the lines above the arm.
    pub head: Vec<String>,
    /// A comment after its `{`.
    pub open: Option<String>,
    /// Around its tail condition.
    pub tail: Comments,
    /// The lines above its `}`.
    pub end: Vec<String>,
    /// A `match` arm's: a comment after the arm.
    pub close: Option<String>,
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
    /// `let x = v;` or `let mut x;`: the variable, and the assignment of `v` to it.
    Let(u16, Option<Assign>),
    /// `let (x, _) = f(…);`, `let x = f(…)?;` or `let Some(x) = f(…) else { … };`.
    LetCall(Box<LetCall>),
    /// A call or primitive as a statement.
    Eval(NodeExpr, OnFalse),
    /// `let x = prim(…);`: declares the variable a primitive's output goes to.
    LetPrim(u16, Box<Intrinsic>),
    Assert(Cond),
    If(Cond, Block, Option<Block>),
    Loop(Block),
    /// `{ … }`: with a label, `break` leaves it.
    Block(Block),
    /// `match x { a | b => { … } _ => { … } }`: what it compares, the arms, and the `_` arm.
    Match(Place, Vec<Arm>, Option<Block>),
    /// `for o in objects(…) { … }`.
    For(Box<For>),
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

/// A call of a function with results whose results go to new variables: the call, then on its
/// true exit a copy of each result into its variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetCall {
    /// One per result, in order.
    pub binds: Vec<Bind>,
    /// The call.
    pub call: NodeExpr,
    pub otherwise: Otherwise,
}

/// A variable a result goes to, or `_`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bind {
    pub var: Option<u16>,
    /// The result's temp, when the producer knows it; the compiler takes it from the callee.
    pub temp: Meta<u16>,
    /// The copy node's origin.
    pub at: Meta<Origin>,
}

/// What a [`LetCall`] does when the call exits false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Otherwise {
    /// `let x = f(…);`: the Error exit.
    Error,
    /// `let x = f(…)?;`: returns false.
    Return,
    /// `let Some(x) = f(…) else { … };`: the block, which has to leave.
    Else(Block),
    /// `if let Some(x) = f(…) { … } else { … }`: the first block after the copies, the second
    /// on the false exit; the variables are the first block's.
    IfLet(Block, Option<Block>),
}

/// `for o in objects(search: …) { … }`: `stack.id = 0`, then the body for each object
/// `set_to_next` moves the stack object to, with `o` standing for `stack`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct For {
    pub name: String,
    /// `stack.id = 0`.
    pub init: Assign,
    /// The `set_to_next` intrinsic.
    pub search: NodeExpr,
    pub body: Block,
    /// The stack object's def–use web it decompiles, by where it is first defined.
    pub web: Meta<Option<DefSite>>,
    /// `for o: Channel in …`: the loop object's type.
    pub ty: Option<Type>,
}

/// An arm of a `match`: per pattern, the comparison it lowers to (`x == a`, with `x` as its left
/// side), and the arm's block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arm {
    pub pats: Vec<Compare>,
    pub body: Block,
}

impl StmtKind {
    /// The blocks a statement holds, in order.
    pub fn blocks(&self) -> Vec<&Block> {
        match self {
            Self::If(_, a, b) => std::iter::once(a).chain(b).collect(),
            Self::Loop(b) | Self::While(_, b) | Self::Block(b) => vec![b],
            Self::Match(_, arms, other) => arms.iter().map(|a| &a.body).chain(other).collect(),
            Self::For(f) => vec![&f.body],
            Self::LetCall(l) => match &l.otherwise {
                Otherwise::Else(b) => vec![b],
                Otherwise::IfLet(a, b) => std::iter::once(a).chain(b).collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    pub fn blocks_mut(&mut self) -> Vec<&mut Block> {
        match self {
            Self::If(_, a, b) => std::iter::once(a).chain(b).collect(),
            Self::Loop(b) | Self::While(_, b) | Self::Block(b) => vec![b],
            Self::Match(_, arms, other) => arms.iter_mut().map(|a| &mut a.body).chain(other).collect(),
            Self::For(f) => vec![&mut f.body],
            Self::LetCall(l) => match &mut l.otherwise {
                Otherwise::Else(b) => vec![b],
                Otherwise::IfLet(a, b) => std::iter::once(a).chain(b).collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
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

/// An assigning Expression node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assign {
    pub lhs: Place,
    pub op: ExprOp,
    pub rhs: Place,
    pub at: Meta<Origin>,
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
    /// A function's results at an exit (`Some((a, b))`, or `(a, b)` without `Option`): true,
    /// after assigning each value to its result temp. An assignment of a temp to itself is
    /// no node.
    Values(Vec<Assign>),
    /// `chance(p%)`.
    Chance(Box<Chance>),
}

/// `chance(p%)`: `temp[0] = random(below: 100)`, then `temp[0] < p`, so true with probability
/// `p` percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chance {
    pub random: Intrinsic,
    pub cmp: Compare,
}

impl Chance {
    /// The roll's place, `temp[0]`.
    pub const ROLL: Place = Place::Ref(DataRef::new(simantics_asm::owner::TEMP, 0));

    /// `chance(p%)`, with the origins of its two nodes.
    pub fn new(p: Place, random: Meta<Origin>, cmp: Meta<Origin>) -> Self {
        Self {
            random: Intrinsic {
                marks: Marks::default(),
                name: "random".to_owned(),
                out: Some(Self::ROLL),
                args: vec![Arg::Named(
                    "below".to_owned(),
                    ArgValue::Place(DataRef::new(simantics_asm::owner::LITERAL, 100).into()),
                )],
                note: Meta(None),
                refs: Meta(Vec::new()),
                at: random,
            },
            cmp: Compare {
                lhs: Self::ROLL,
                op: CmpOp::Lt,
                rhs: p,
                at: cmp,
            },
        }
    }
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
            Self::Call(c) => c.note.0.as_deref(),
            Self::Intrinsic(i) => i.note.0.as_deref(),
            _ => None,
        }
    }

    pub fn origin(&self) -> Origin {
        match self {
            Self::Compare(c) => c.at.0,
            Self::Method(m) => m.at.0,
            Self::Call(c) => c.at.0,
            Self::Intrinsic(i) => i.at.0,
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
    /// The Expression operator.
    pub fn code(self) -> ExprOp {
        match self {
            Self::Gt => ExprOp::Gt,
            Self::Lt => ExprOp::Lt,
            Self::Eq => ExprOp::Eq,
            Self::Ge => ExprOp::Ge,
            Self::Le => ExprOp::Le,
            Self::Ne => ExprOp::Ne,
        }
    }

    pub fn from_code(op: ExprOp) -> Option<Self> {
        Some(match op {
            ExprOp::Gt => Self::Gt,
            ExprOp::Lt => Self::Lt,
            ExprOp::Eq => Self::Eq,
            ExprOp::Ge => Self::Ge,
            ExprOp::Le => Self::Le,
            ExprOp::Ne => Self::Ne,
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
    pub lhs: Place,
    pub op: CmpOp,
    pub rhs: Place,
    pub at: Meta<Origin>,
}

impl Compare {
    pub fn negated(self) -> Self {
        Self {
            op: self.op.negated(),
            ..self
        }
    }
}

/// The most nodes a compiled tree has: every node index and the fall-off target stay below the
/// exit codes, `0xFFFB` and up.
pub const MAX_NODES: usize = 0xFFFA;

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
    pub note: Meta<Option<String>>,
    /// The tree a named callee stands for, when the producer knows it.
    pub tree: Meta<Option<u16>>,
    /// The callee's declared parameter types, when the producer knows them; `None` is `i16`.
    pub params: Meta<Vec<Option<Type>>>,
    /// What a method call is, which the producer resolves: the decompiler from the node, the
    /// parser from the declarations.
    pub dynamic: Meta<Option<std::sync::Arc<Dynamic>>>,
    pub at: Meta<Origin>,
}

/// A method call as the game runs it: the Run Tree by Name node, and the temps its results
/// are in with their types (`None` is `i16`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dynamic {
    pub node: Intrinsic,
    pub results: Vec<u16>,
    pub types: Vec<Option<Type>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
    Name(String),
    /// `bhav(0x2016)`.
    Id(u16),
    /// `channel.like_value(me)`: an interface's method on the stack object, run by name. `me`
    /// says whether the method declares `me`, which the call then passes.
    Method {
        name: String,
        me: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallArgs {
    /// `f(a, b, …)`.
    List(Vec<Place>),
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
    /// `out = prim(…)`: the place written by the one field that is all the primitive changes
    /// (`simantics_ir::semantics::output_field`), left out of `args`.
    pub out: Option<Place>,
    pub args: Vec<Arg>,
    /// A trailing comment: what a number refers to.
    pub note: Meta<Option<String>>,
    /// The strings and objects arguments name, by field.
    pub refs: Meta<Vec<(&'static str, PrimRef)>>,
    pub at: Meta<Origin>,
}

impl Intrinsic {
    /// Calls `f` on its output and every place among its arguments.
    pub fn visit_places(&mut self, f: &mut dyn FnMut(Origin, &mut Place)) {
        let at = self.at.0;
        if let Some(p) = &mut self.out {
            f(at, p);
        }
        for a in &mut self.args {
            match a {
                Arg::Named(_, ArgValue::Place(p)) | Arg::Positional(ArgValue::Place(p)) => f(at, p),
                Arg::Named(_, ArgValue::List(v)) | Arg::Positional(ArgValue::List(v)) => {
                    v.iter_mut().for_each(|p| f(at, p))
                }
                _ => {}
            }
        }
    }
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
    Place(Place),
    List(Vec<Place>),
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
