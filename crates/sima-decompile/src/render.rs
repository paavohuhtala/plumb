//! Structured code to Sima statements: jumps become fall-through, `break`, `continue`, labelled
//! `break` and `continue`, or `goto`.

use std::collections::BTreeSet;

use sima::ast::{Block, Cond, Stmt, StmtKind};

use crate::graph::{Graph, To};
use crate::structure::S;

pub struct Render<'a> {
    pub g: &'a Graph,
    pub stmt: &'a dyn Fn(u32) -> StmtKind,
    pub cond: &'a dyn Fn(u32) -> Cond,
    /// Vertices a jump names.
    labels: BTreeSet<u32>,
    pub gotos: usize,
    /// Labelled `break`s and `continue`s.
    pub labelled: usize,
}

/// Marks the statement that starts a vertex's code until labels are known.
const ORIGIN: char = '\u{0}';

impl<'a> Render<'a> {
    pub fn new(g: &'a Graph, stmt: &'a dyn Fn(u32) -> StmtKind, cond: &'a dyn Fn(u32) -> Cond) -> Self {
        Self {
            g,
            stmt,
            cond,
            labels: BTreeSet::new(),
            gotos: 0,
            labelled: 0,
        }
    }

    pub fn render(&mut self, code: &[S]) -> Vec<Stmt> {
        let mut out = self.seq(code, None, &mut Vec::new());
        let mut done = BTreeSet::new();
        self.place_labels(&mut out, &mut done);
        out
    }

    pub fn label(&self, v: u32) -> String {
        format!("n{}", self.g.v[v as usize].node())
    }

    fn origin(v: u32) -> Option<String> {
        Some(format!("{ORIGIN}{v}"))
    }

    fn seq(&mut self, code: &[S], follow: Option<u32>, loops: &mut Vec<(u32, Option<u32>)>) -> Vec<Stmt> {
        let mut out = Vec::new();
        for (i, s) in code.iter().enumerate() {
            let f = if i + 1 < code.len() {
                start(&code[i + 1..], follow)
            } else {
                follow
            };
            self.visit(s, f, loops, &mut out);
        }
        out
    }

    fn visit(&mut self, s: &S, f: Option<u32>, loops: &mut Vec<(u32, Option<u32>)>, out: &mut Vec<Stmt>) {
        match s {
            S::Stmt(x) => out.push(Stmt {
                label: Self::origin(*x),
                kind: (self.stmt)(*x),
            }),
            S::If(x, a, b) => {
                let then = Block::new(self.seq(a, f, loops));
                let otherwise = Block::new(self.seq(b, f, loops));
                out.push(Stmt {
                    label: Self::origin(*x),
                    kind: StmtKind::If((self.cond)(*x), then, Some(otherwise)),
                });
            }
            S::Block(body) => out.extend(self.seq(body, f, loops)),
            S::Loop(h, body) => {
                loops.push((*h, f));
                let body = Block::new(self.seq(body, Some(*h), loops));
                loops.pop();
                out.push(Stmt {
                    label: Self::origin(*h),
                    kind: StmtKind::Loop(body),
                });
            }
            S::Br(y) | S::Cont(y) | S::Goto(y) => out.extend(self.jump(*y, f, loops).map(Stmt::new)),
            S::Exit(to) => out.push(Stmt::new(match to {
                To::True => StmtKind::Return(Cond::True),
                To::False => StmtKind::Return(Cond::False),
                To::Error => StmtKind::Error,
                To::FallOff => StmtKind::FallOffEnd,
                To::V(_) => unreachable!("an exit names no vertex"),
            })),
        }
    }

    /// The statement that takes control to `y` from a place that would go on to `f`.
    fn jump(&mut self, y: u32, f: Option<u32>, loops: &[(u32, Option<u32>)]) -> Option<StmtKind> {
        if f == Some(y) {
            return None;
        }
        if let Some(&(h, after)) = loops.last() {
            if h == y {
                return Some(StmtKind::Continue(None));
            }
            if after == Some(y) {
                return Some(StmtKind::Break(None));
            }
        }
        for &(h, after) in loops.iter().rev().skip(1) {
            if h == y || after == Some(y) {
                self.labels.insert(h);
                self.labelled += 1;
                let l = Some(self.label(h));
                return Some(if h == y {
                    StmtKind::Continue(l)
                } else {
                    StmtKind::Break(l)
                });
            }
        }
        self.labels.insert(y);
        self.gotos += 1;
        Some(StmtKind::Goto(self.label(y)))
    }

    /// Turns origin marks into labels where a jump names the vertex: on the outermost statement
    /// that starts its code.
    fn place_labels(&self, stmts: &mut [Stmt], done: &mut BTreeSet<u32>) {
        for s in stmts {
            if let Some(mark) = s.label.take()
                && let Some(v) = mark.strip_prefix(ORIGIN)
            {
                let v: u32 = v.parse().unwrap();
                if self.labels.contains(&v) && done.insert(v) {
                    s.label = Some(self.label(v));
                }
            }
            match &mut s.kind {
                StmtKind::If(_, a, b) => {
                    self.place_labels(&mut a.stmts, done);
                    if let Some(b) = b {
                        self.place_labels(&mut b.stmts, done);
                    }
                }
                StmtKind::Loop(b) | StmtKind::While(_, b) => self.place_labels(&mut b.stmts, done),
                _ => {}
            }
        }
    }
}

/// The vertex control reaches first in `code`, or `follow` if `code` is empty.
fn start(code: &[S], follow: Option<u32>) -> Option<u32> {
    match code.first() {
        None => follow,
        Some(S::Stmt(x) | S::If(x, ..) | S::Loop(x, _) | S::Br(x) | S::Cont(x) | S::Goto(x)) => Some(*x),
        Some(S::Block(body)) => start(body, start(&code[1..], follow)),
        Some(S::Exit(_)) => None,
    }
}
