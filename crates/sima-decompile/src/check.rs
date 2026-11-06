//! A check of the structurer: the decompiled function, lowered by the rules of
//! `docs/sima-reference.md` ("Lowering"), must run the same nodes in the same order as the tree,
//! edge for edge. Nodes are compared by their Sima forms, so this checks control flow, not
//! operands; the compiler's round trip checks those.

use std::collections::{HashMap, HashSet};

use sima::ast::{Assign, Block, CmpOp, Cond, Function, NodeExpr, OnFalse, Stmt, StmtKind};

use crate::graph::To;

/// A lowered vertex.
#[derive(Debug, Clone)]
enum L {
    /// A join or a label: goes on to the vertex it names, once known.
    Nop(Option<usize>),
    Node(Form, usize, usize),
    Exit(To),
    /// Past the end of the function body, which a body must never reach.
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    Assign(Assign),
    Expr(NodeExpr),
}

const TRUE: usize = 0;
const FALSE: usize = 1;
const ERROR: usize = 2;
const FALL_OFF: usize = 3;
const END: usize = 4;

struct Lower {
    v: Vec<L>,
    labels: HashMap<String, usize>,
    /// Enclosing loops and blocks: label, a loop's head, the vertex after it.
    loops: Vec<(Option<String>, Option<usize>, usize)>,
}

impl Lower {
    fn add(&mut self, l: L) -> usize {
        self.v.push(l);
        self.v.len() - 1
    }

    fn block(&mut self, b: &Block, next: usize) -> usize {
        let mut next = match &b.tail {
            Some(c) => self.cond(c, TRUE, FALSE),
            None => next,
        };
        for s in b.stmts.iter().rev() {
            next = self.stmt(s, next);
        }
        next
    }

    fn stmt(&mut self, s: &Stmt, next: usize) -> usize {
        let entry = match &s.kind {
            StmtKind::Assign(a) | StmtKind::Let(_, Some(a)) => self.add(L::Node(Form::Assign(*a), next, ERROR)),
            StmtKind::Let(_, None) => next,
            StmtKind::LetPrim(_, i) => self.add(L::Node(Form::Expr(NodeExpr::Intrinsic((**i).clone())), next, ERROR)),
            StmtKind::LetCall(l) => {
                let after = match &l.otherwise {
                    sima::ast::Otherwise::IfLet(then, _) => self.block(then, next),
                    _ => next,
                };
                let copies = l.binds.iter().rev().fold(after, |next, b| match b.var {
                    Some(v) => self.add(L::Node(
                        Form::Assign(sima::ast::Assign {
                            lhs: sima::ast::Place::Var(v),
                            op: 0x05,
                            rhs: sima::ast::Place::Ref(sima::ast::DataRef::new(simantics_asm::owner::TEMP, b.temp.0)),
                            at: b.at,
                        }),
                        next,
                        ERROR,
                    )),
                    None => next,
                });
                let f = match &l.otherwise {
                    sima::ast::Otherwise::Error => ERROR,
                    sima::ast::Otherwise::Return => FALSE,
                    sima::ast::Otherwise::Else(b) | sima::ast::Otherwise::IfLet(_, Some(b)) => self.block(b, next),
                    sima::ast::Otherwise::IfLet(_, None) => next,
                };
                self.add(L::Node(Form::Expr(l.call.clone()), copies, f))
            }
            StmtKind::Match(_, arms, other) => {
                let mut miss = match other {
                    Some(b) => self.block(b, next),
                    None => next,
                };
                for a in arms.iter().rev() {
                    let body = self.block(&a.body, next);
                    let pats = Cond::or(a.pats.iter().map(|p| Cond::Node(NodeExpr::Compare(*p))).collect());
                    miss = self.cond(&pats, body, miss);
                }
                miss
            }
            StmtKind::Eval(e, on_false) => {
                let f = match on_false {
                    OnFalse::Error => ERROR,
                    OnFalse::Return => FALSE,
                    OnFalse::Ignore => next,
                };
                self.add(L::Node(Form::Expr(e.clone()), next, f))
            }
            StmtKind::Assert(c) => self.cond(c, next, ERROR),
            StmtKind::If(c, a, b) => {
                let a = self.block(a, next);
                let b = b.as_ref().map_or(next, |b| self.block(b, next));
                self.cond(c, a, b)
            }
            StmtKind::Loop(b) => {
                let head = self.add(L::Nop(None));
                self.loops.push((s.label.clone(), Some(head), next));
                let body = self.block(b, head);
                self.loops.pop();
                self.v[head] = L::Nop(Some(body));
                head
            }
            StmtKind::While(c, b) => {
                let head = self.add(L::Nop(None));
                self.loops.push((s.label.clone(), Some(head), next));
                let body = self.block(b, head);
                self.loops.pop();
                let test = self.cond(c, body, next);
                self.v[head] = L::Nop(Some(test));
                head
            }
            StmtKind::For(fr) => {
                let head = self.add(L::Nop(None));
                self.loops.push((s.label.clone(), Some(head), next));
                let body = self.block(&fr.body, head);
                self.loops.pop();
                let test = self.cond(&Cond::Node(fr.search.clone()), body, next);
                self.v[head] = L::Nop(Some(test));
                self.add(L::Node(Form::Assign(fr.init), head, ERROR))
            }
            StmtKind::Block(b) => {
                self.loops.push((s.label.clone(), None, next));
                let body = self.block(b, next);
                self.loops.pop();
                body
            }
            StmtKind::Break(l) => self.find_loop(l).map_or(END, |(_, after)| after),
            StmtKind::Continue(l) => self.find_loop(l).and_then(|(head, _)| head).unwrap_or(END),
            StmtKind::Goto(l) => self.label(l),
            StmtKind::Return(c) => self.cond(c, TRUE, FALSE),
            StmtKind::Error => ERROR,
            StmtKind::FallOffEnd => FALL_OFF,
        };
        match &s.label {
            Some(l) => {
                let at = self.label(l);
                self.v[at] = L::Nop(Some(entry));
                at
            }
            None => entry,
        }
    }

    fn find_loop(&self, l: &Option<String>) -> Option<(Option<usize>, usize)> {
        let found = match l {
            None => self.loops.iter().rev().find(|(_, head, _)| head.is_some()),
            Some(l) => self.loops.iter().rev().find(|(name, ..)| name.as_ref() == Some(l)),
        };
        found.map(|&(_, head, after)| (head, after))
    }

    fn label(&mut self, l: &str) -> usize {
        if let Some(&at) = self.labels.get(l) {
            return at;
        }
        let at = self.add(L::Nop(None));
        self.labels.insert(l.to_owned(), at);
        at
    }

    fn cond(&mut self, c: &Cond, t: usize, f: usize) -> usize {
        match c {
            Cond::True => t,
            Cond::False => f,
            Cond::Values(v) => v
                .iter()
                .rev()
                .filter(|a| a.lhs != a.rhs)
                .fold(t, |next, a| self.add(L::Node(Form::Assign(*a), next, ERROR))),
            Cond::Node(e) => self.add(L::Node(Form::Expr(e.clone()), t, f)),
            Cond::Chance(ch) => {
                let cmp = self.add(L::Node(Form::Expr(NodeExpr::Compare(ch.cmp)), t, f));
                self.add(L::Node(Form::Expr(NodeExpr::Intrinsic(ch.random.clone())), cmp, ERROR))
            }
            Cond::Not(c) => self.cond(c, f, t),
            Cond::And(items) => items.iter().rev().fold(t, |next, c| self.cond(c, next, f)),
            Cond::Or(items) => items.iter().rev().fold(f, |next, c| self.cond(c, t, next)),
        }
    }

    /// The first vertex that isn't a `Nop`, or `None` for a cycle of them.
    fn resolve(&self, mut at: usize) -> Option<usize> {
        for _ in 0..=self.v.len() {
            match self.v[at] {
                L::Nop(Some(next)) => at = next,
                L::Nop(None) => return None,
                _ => return Some(at),
            }
        }
        None
    }
}

/// One node of the tree: its form and the edges it can take (`None` where it never does).
pub struct Node {
    pub form: Form,
    pub on_true: Option<To>,
    pub on_false: Option<To>,
}

/// A comparison as one of `>`, `<` and `==`, and whether the edges swap to get there.
fn canonical(form: &Form) -> (Form, bool) {
    if let Form::Expr(NodeExpr::Compare(c)) = form
        && matches!(c.op, CmpOp::Le | CmpOp::Ge | CmpOp::Ne)
    {
        return (Form::Expr(NodeExpr::Compare(c.negated())), true);
    }
    (form.clone(), false)
}

/// Checks `f` against the tree's nodes, entered at node 0. The error says where they differ.
pub fn check(f: &Function, nodes: &[Node]) -> Result<(), String> {
    let mut lw = Lower {
        v: vec![
            L::Exit(To::True),
            L::Exit(To::False),
            L::Exit(To::Error),
            L::Exit(To::FallOff),
            L::End,
        ],
        labels: HashMap::new(),
        loops: Vec::new(),
    };
    let entry = lw.block(&f.body, END);
    if let Some((l, _)) = lw.labels.iter().find(|&(_, &at)| matches!(lw.v[at], L::Nop(None))) {
        return Err(format!("goto '{l} names no statement"));
    }
    if nodes.is_empty() {
        return Ok(());
    }
    let mut seen = HashSet::new();
    let mut work = vec![(To::V(0), entry)];
    while let Some((o, l)) = work.pop() {
        if !seen.insert((o, l)) {
            continue;
        }
        let Some(at) = lw.resolve(l) else {
            return Err(format!("{o:?}: the Sima loops without running a node"));
        };
        match (o, &lw.v[at]) {
            (To::V(n), L::Node(form, t, f)) => {
                let node = &nodes[n as usize];
                let (want, swap_o) = canonical(&node.form);
                let (got, swap_l) = canonical(form);
                if want != got {
                    return Err(format!("node {n}: expected {:?}, the Sima runs {:?}", node.form, form));
                }
                let (t, f) = if swap_o != swap_l { (*f, *t) } else { (*t, *f) };
                if let Some(to) = node.on_true {
                    work.push((to, t));
                }
                if let Some(to) = node.on_false {
                    work.push((to, f));
                }
            }
            (To::V(n), other) => return Err(format!("node {n}: the Sima goes to {other:?}")),
            (exit, L::Exit(e)) if exit == *e => {}
            (exit, other) => return Err(format!("{exit:?}: the Sima goes to {other:?}")),
        }
    }
    Ok(())
}
