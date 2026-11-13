//! The syntax tree the decompiler builds and `print` writes out.

use crate::chunk::LuaStr;

/// A local variable of the chunk. Names are given when the tree is printed.
pub type Id = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    /// `a > b` and `a >= b`, which compile as `b < a` and `b <= a`.
    Gt,
    Ge,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Pow => "^",
            BinOp::Eq => "==",
            BinOp::Ne => "~=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
        }
    }

    /// The left and right priorities of `lparser.c`.
    pub fn priorities(self) -> (u8, u8) {
        match self {
            BinOp::Add | BinOp::Sub => (6, 6),
            BinOp::Mul | BinOp::Div => (7, 7),
            BinOp::Pow => (10, 9),
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => (3, 3),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

/// One item of a table constructor, in source order.
#[derive(Clone, Debug)]
pub enum Item {
    Pos(Expr),
    /// `key = value`, written `name = value` when `named` and `[key] = value` otherwise; only
    /// the named ones are counted in the hash size `NEWTABLE` is given.
    Rec(Expr, Expr, bool),
}

/// A call. `closed` is set when the call was compiled to give exactly one value, which source
/// text only repeats in a position that would otherwise take them all.
#[derive(Clone, Debug)]
pub struct Call {
    pub func: Expr,
    pub method: Option<(LuaStr, usize)>,
    pub args: Vec<Expr>,
    pub closed: bool,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Nil,
    True,
    False,
    /// A number with the index of its constant, which orders operands that source text could
    /// write either way round.
    Num(f64, usize),
    Str(LuaStr, usize),
    Local(Id),
    Global(LuaStr, usize),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Call>),
    Func(Box<Func>),
    Table(Vec<Item>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Un(UnOp, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    /// `a .. b .. c` compiled to one `CONCAT`.
    Concat(Vec<Expr>),
}

impl Expr {
    /// `not e`, with `not (a == b)` as `a ~= b`, which compiles the same.
    pub fn not(e: Expr) -> Expr {
        match e {
            Expr::Bin(BinOp::Eq, a, b) => Expr::Bin(BinOp::Ne, a, b),
            Expr::Bin(BinOp::Ne, a, b) => Expr::Bin(BinOp::Eq, a, b),
            Expr::Un(UnOp::Not, inner) => *inner,
            e => Expr::Un(UnOp::Not, Box::new(e)),
        }
    }

    pub fn and(a: Expr, b: Expr) -> Expr {
        Expr::And(Box::new(a), Box::new(b))
    }

    pub fn or(a: Expr, b: Expr) -> Expr {
        Expr::Or(Box::new(a), Box::new(b))
    }

    /// The lowest constant index the expression refers to, for ordering operands.
    pub fn first_constant(&self) -> Option<usize> {
        match self {
            Expr::Num(_, k) | Expr::Str(_, k) | Expr::Global(_, k) => Some(*k),
            Expr::Index(a, b) | Expr::Bin(_, a, b) | Expr::And(a, b) | Expr::Or(a, b) => {
                [a.first_constant(), b.first_constant()].into_iter().flatten().min()
            }
            Expr::Un(_, a) => a.first_constant(),
            Expr::Call(c) => std::iter::once(c.func.first_constant())
                .chain(c.method.as_ref().map(|m| Some(m.1)))
                .chain(c.args.iter().map(Expr::first_constant))
                .flatten()
                .min(),
            Expr::Concat(v) => v.iter().filter_map(Expr::first_constant).min(),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Func {
    /// Parameters, then the vararg table `arg` when the function is vararg.
    pub params: Vec<Id>,
    pub vararg: bool,
    pub body: Vec<Stat>,
    /// How many functions enclose this one; names it declares carry it.
    pub depth: usize,
    /// The source line the function starts on, which the printed text has to reproduce.
    pub line: i32,
}

#[derive(Clone, Debug)]
pub enum Stat {
    Local(Vec<Id>, Vec<Expr>),
    LocalFunc(Id, Func),
    Assign(Vec<Expr>, Vec<Expr>),
    Call(Expr),
    If(Vec<(Expr, Vec<Stat>)>, Option<Vec<Stat>>),
    While(Expr, Vec<Stat>),
    Repeat(Vec<Stat>, Expr),
    NumFor {
        var: Id,
        start: Expr,
        limit: Expr,
        step: Option<Expr>,
        body: Vec<Stat>,
    },
    GenFor {
        vars: Vec<Id>,
        exprs: Vec<Expr>,
        body: Vec<Stat>,
    },
    Return(Vec<Expr>),
    Break,
}
