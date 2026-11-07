//! Lowering: a function's statements as a graph of nodes and exits, by the rules of
//! `docs/sima-reference.md` ("Lowering"). The compiler lowers to encoded nodes; the
//! decompiler's check lowers to Sima forms and compares them with the tree. Both take the
//! structure from here and give the nodes through [`Emit`].

use std::collections::HashMap;

use crate::ast::{
    Assign, Block, Cond, DataRef, ExprOp, Function, LetCall, NodeExpr, OnFalse, Otherwise, Place, Stmt, StmtKind,
};

/// A tree exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Exit {
    True,
    False,
    Error,
    FallOff,
}

/// A lowered vertex.
#[derive(Debug, Clone)]
pub enum V<N> {
    /// A join or a label: goes on to the vertex it names, once known.
    Nop(Option<usize>),
    /// A node, going to `t` when it exits true and `f` when it exits false.
    Node {
        node: N,
        t: usize,
        f: usize,
    },
    Exit(Exit),
    /// Past the end of the function body, which a body must never reach.
    End,
}

pub const TRUE: usize = 0;
pub const FALSE: usize = 1;
pub const ERROR: usize = 2;
pub const FALL_OFF: usize = 3;
pub const END: usize = 4;

/// What a lowering makes of the nodes a function runs.
pub trait Emit {
    type Node;
    /// The node a node expression runs.
    fn node(&mut self, e: &NodeExpr) -> Result<Self::Node, String>;
    /// The node an assignment runs.
    fn assign(&mut self, a: &Assign) -> Self::Node;
    /// Whether `let v = …;` runs its assignment.
    fn emits_let(&self, _var: u16) -> bool {
        true
    }
    /// The temps a `let` call's results come from, one per bind.
    fn results(&self, l: &LetCall) -> Result<Vec<u16>, String>;
    /// Whether the `index`th `for` loop, in lowering order, runs its reset.
    fn emits_reset(&self, _index: usize) -> bool {
        true
    }
}

/// A lowered function: its vertices from [`TRUE`] to [`END`] first, its entry, and its labels.
pub struct Lowered<N> {
    pub v: Vec<V<N>>,
    pub entry: usize,
    pub labels: HashMap<String, usize>,
    /// Per `for` loop, in lowering order, its reset's vertex.
    pub resets: Vec<Option<usize>>,
}

impl<N> Lowered<N> {
    pub fn add(&mut self, v: V<N>) -> usize {
        self.v.push(v);
        self.v.len() - 1
    }

    /// The vertex a jump to `at` lands on: a node or an exit.
    pub fn resolve(&self, mut at: usize) -> Result<usize, String> {
        for _ in 0..=self.v.len() {
            match &self.v[at] {
                V::Nop(Some(next)) => at = *next,
                V::Nop(None) => {
                    let name = self.labels.iter().find(|&(_, &v)| v == at).map(|(l, _)| l.clone());
                    return Err(match name {
                        Some(l) => format!("goto '{l} names no statement"),
                        None => "a jump goes nowhere".to_owned(),
                    });
                }
                V::End => return Err("the body can run past its end; end it with a return".to_owned()),
                _ => return Ok(at),
            }
        }
        Err("a loop runs no node".to_owned())
    }
}

/// Lowers `f`'s body.
pub fn lower<E: Emit>(f: &Function, emit: &mut E) -> Result<Lowered<E::Node>, String> {
    let mut lw = Lower {
        out: Lowered {
            v: vec![
                V::Exit(Exit::True),
                V::Exit(Exit::False),
                V::Exit(Exit::Error),
                V::Exit(Exit::FallOff),
                V::End,
            ],
            entry: END,
            labels: HashMap::new(),
            resets: Vec::new(),
        },
        loops: Vec::new(),
        emit,
    };
    lw.out.entry = lw.block(&f.body, END)?;
    Ok(lw.out)
}

struct Lower<'a, E: Emit> {
    out: Lowered<E::Node>,
    /// Enclosing loops and blocks: label, a loop's head, the vertex after it.
    loops: Vec<(Option<String>, Option<usize>, usize)>,
    emit: &'a mut E,
}

impl<E: Emit> Lower<'_, E> {
    fn add(&mut self, v: V<E::Node>) -> usize {
        self.out.add(v)
    }

    fn node(&mut self, e: &NodeExpr, t: usize, f: usize) -> Result<usize, String> {
        let node = self.emit.node(e)?;
        Ok(self.add(V::Node { node, t, f }))
    }

    fn assign(&mut self, a: &Assign, t: usize) -> usize {
        let node = self.emit.assign(a);
        self.add(V::Node { node, t, f: ERROR })
    }

    fn block(&mut self, b: &Block, next: usize) -> Result<usize, String> {
        let mut next = match &b.tail {
            Some(c) => self.cond(c, TRUE, FALSE)?,
            None => next,
        };
        for s in b.stmts.iter().rev() {
            next = self.stmt(s, next)?;
        }
        Ok(next)
    }

    /// A loop's body, with `head` as where `continue` goes and `next` where `break` does.
    fn looped(
        &mut self,
        label: &Option<String>,
        head: Option<usize>,
        next: usize,
        body: &Block,
    ) -> Result<usize, String> {
        self.loops.push((label.clone(), head, next));
        let body = self.block(body, head.unwrap_or(next));
        self.loops.pop();
        body
    }

    fn stmt(&mut self, s: &Stmt, next: usize) -> Result<usize, String> {
        let entry = match &s.kind {
            StmtKind::Assign(a) => self.assign(a, next),
            StmtKind::Let(v, Some(a)) if self.emit.emits_let(*v) => self.assign(a, next),
            StmtKind::Let(..) => next,
            StmtKind::LetCall(l) => {
                let temps = self.emit.results(l)?;
                if temps.len() != l.binds.len() {
                    return Err(format!("the callee returns {} results", temps.len()));
                }
                let mut copies = match &l.otherwise {
                    Otherwise::IfLet(then, _) => self.block(then, next)?,
                    _ => next,
                };
                for (b, &t) in l.binds.iter().zip(&temps).rev() {
                    let Some(v) = b.var else { continue };
                    let a = Assign {
                        lhs: Place::Var(v),
                        op: ExprOp::Assign,
                        rhs: Place::Ref(DataRef::new(simantics_asm::owner::TEMP, t)),
                        at: b.at,
                    };
                    copies = self.assign(&a, copies);
                }
                let f = match &l.otherwise {
                    Otherwise::Error => ERROR,
                    Otherwise::Return => FALSE,
                    Otherwise::Else(b) | Otherwise::IfLet(_, Some(b)) => self.block(b, next)?,
                    Otherwise::IfLet(_, None) => next,
                };
                self.node(&l.call, copies, f)?
            }
            StmtKind::Match(_, arms, other) => {
                let mut miss = match other {
                    Some(b) => self.block(b, next)?,
                    None => next,
                };
                for a in arms.iter().rev() {
                    let body = self.block(&a.body, next)?;
                    let pats = Cond::or(a.pats.iter().map(|p| Cond::Node(NodeExpr::Compare(*p))).collect());
                    miss = self.cond(&pats, body, miss)?;
                }
                miss
            }
            StmtKind::Eval(e, on_false) => {
                let f = match on_false {
                    OnFalse::Error => ERROR,
                    OnFalse::Return => FALSE,
                    OnFalse::Ignore => next,
                };
                self.node(e, next, f)?
            }
            StmtKind::LetPrim(_, i) => self.node(&NodeExpr::Intrinsic((**i).clone()), next, ERROR)?,
            StmtKind::Assert(c) => self.cond(c, next, ERROR)?,
            StmtKind::If(c, a, b) => {
                let a = self.block(a, next)?;
                let b = match b {
                    Some(b) => self.block(b, next)?,
                    None => next,
                };
                self.cond(c, a, b)?
            }
            StmtKind::Loop(b) | StmtKind::While(_, b) => {
                let head = self.add(V::Nop(None));
                let body = self.looped(&s.label, Some(head), next, b)?;
                let start = match &s.kind {
                    StmtKind::While(c, _) => self.cond(c, body, next)?,
                    _ => body,
                };
                self.out.v[head] = V::Nop(Some(start));
                head
            }
            StmtKind::For(fr) => {
                let head = self.add(V::Nop(None));
                let body = self.looped(&s.label, Some(head), next, &fr.body)?;
                let test = self.node(&fr.search, body, next)?;
                self.out.v[head] = V::Nop(Some(test));
                if self.emit.emits_reset(self.out.resets.len()) {
                    let reset = self.assign(&fr.init, head);
                    self.out.resets.push(Some(reset));
                    reset
                } else {
                    self.out.resets.push(None);
                    head
                }
            }
            StmtKind::Block(b) => self.looped(&s.label, None, next, b)?,
            StmtKind::Break(l) => self.find_loop(l)?.1,
            StmtKind::Continue(l) => self
                .find_loop(l)?
                .0
                .ok_or_else(|| "`continue` names a block".to_owned())?,
            StmtKind::Goto(l) => self.label(l),
            StmtKind::Return(c) => self.cond(c, TRUE, FALSE)?,
            StmtKind::Error => ERROR,
            StmtKind::FallOffEnd => FALL_OFF,
        };
        Ok(match &s.label {
            Some(l) => {
                let at = self.label(l);
                if matches!(self.out.v[at], V::Nop(Some(_))) {
                    return Err(format!("label '{l} is defined twice"));
                }
                self.out.v[at] = V::Nop(Some(entry));
                at
            }
            None => entry,
        })
    }

    /// The head and the vertex after the loop a `break` or `continue` names, or the vertex
    /// after the labelled block.
    fn find_loop(&self, l: &Option<String>) -> Result<(Option<usize>, usize), String> {
        let found = match l {
            None => self.loops.iter().rev().find(|(_, head, _)| head.is_some()),
            Some(l) => self.loops.iter().rev().find(|(name, ..)| name.as_ref() == Some(l)),
        };
        found.map(|&(_, head, after)| (head, after)).ok_or_else(|| match l {
            None => "`break` or `continue` outside a loop".to_owned(),
            Some(l) => format!("no enclosing loop is labelled '{l}"),
        })
    }

    fn label(&mut self, l: &str) -> usize {
        if let Some(&at) = self.out.labels.get(l) {
            return at;
        }
        let at = self.add(V::Nop(None));
        self.out.labels.insert(l.to_owned(), at);
        at
    }

    fn cond(&mut self, c: &Cond, t: usize, f: usize) -> Result<usize, String> {
        Ok(match c {
            Cond::True => t,
            Cond::False => f,
            Cond::Values(v) => {
                let mut next = t;
                for a in v.iter().rev().filter(|a| a.lhs != a.rhs) {
                    next = self.assign(a, next);
                }
                next
            }
            Cond::Node(e) => self.node(e, t, f)?,
            Cond::Chance(ch) => {
                let cmp = self.node(&NodeExpr::Compare(ch.cmp), t, f)?;
                self.node(&NodeExpr::Intrinsic(ch.random.clone()), cmp, ERROR)?
            }
            Cond::Not(c) => self.cond(c, f, t)?,
            Cond::And(items) => {
                let mut next = t;
                for c in items.iter().rev() {
                    next = self.cond(c, next, f)?;
                }
                next
            }
            Cond::Or(items) => {
                let mut next = f;
                for c in items.iter().rev() {
                    next = self.cond(c, t, next)?;
                }
                next
            }
        })
    }
}
