//! Structured code to Sima statements: jumps become fall-through, `break`, `continue`, labelled
//! `break` and `continue`, or `goto`. A jump forward to the code after a block leaves the block
//! with a `break` labelled after that code: `'n6: { … break 'n6; … }`.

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
    /// Labelled `break`s and `continue`s of loops.
    pub labelled: usize,
    /// `break`s out of blocks.
    pub block_breaks: usize,
    /// Each `goto`'s target and kind.
    pub targets: Vec<(u32, Jump)>,
    /// The vertices placed in each enclosing loop.
    inside: Vec<BTreeSet<u32>>,
    /// The labels of blocks a `break` leaves, and the vertex after each.
    blocks: Vec<(String, u32)>,
}

/// Why a jump is a `goto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// Into a cycle past its header: an irreducible region.
    Retreat,
    /// Out of a loop to code not right after an enclosing one.
    Exit,
    /// Forward to code placed later, not the code that follows.
    Forward,
}

/// An enclosing loop or block.
#[derive(Debug, Clone, Copy)]
struct Frame {
    /// A loop's header.
    head: Option<u32>,
    /// The vertex control reaches after it.
    after: Option<u32>,
    /// Whether a `break` names the block.
    used: bool,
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
            block_breaks: 0,
            targets: Vec::new(),
            inside: Vec::new(),
            blocks: Vec::new(),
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

    fn seq(&mut self, code: &[S], follow: Option<u32>, loops: &mut Vec<Frame>) -> Vec<Stmt> {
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

    fn visit(&mut self, s: &S, f: Option<u32>, loops: &mut Vec<Frame>, out: &mut Vec<Stmt>) {
        match s {
            S::Stmt(x) => out.push(Stmt {
                comments: Default::default(),
                label: Self::origin(*x),
                kind: (self.stmt)(*x),
            }),
            S::If(x, a, b) => {
                let then = Block::new(self.seq(a, f, loops));
                let otherwise = Block::new(self.seq(b, f, loops));
                out.push(Stmt {
                    comments: Default::default(),
                    label: Self::origin(*x),
                    kind: StmtKind::If((self.cond)(*x), then, Some(otherwise)),
                });
            }
            S::Block(body) => {
                loops.push(Frame {
                    head: None,
                    after: f,
                    used: false,
                });
                let inner = self.seq(body, f, loops);
                let frame = loops.pop().expect("the block's frame");
                match f {
                    Some(y) if frame.used => {
                        let label = self.label(y);
                        self.blocks.push((label.clone(), y));
                        out.push(Stmt {
                            comments: Default::default(),
                            label: Some(label),
                            kind: StmtKind::Block(Block::new(inner)),
                        });
                    }
                    _ => out.extend(inner),
                }
            }
            S::Loop(h, body) => {
                loops.push(Frame {
                    head: Some(*h),
                    after: f,
                    used: false,
                });
                let mut placed = BTreeSet::from([*h]);
                vertices(body, &mut placed);
                self.inside.push(placed);
                let body = Block::new(self.seq(body, Some(*h), loops));
                self.inside.pop();
                loops.pop();
                out.push(Stmt {
                    comments: Default::default(),
                    label: Self::origin(*h),
                    kind: StmtKind::Loop(body),
                });
            }
            S::Br(y) | S::Cont(y) => out.extend(self.jump(*y, f, loops, false).map(Stmt::new)),
            S::Goto(y) => out.extend(self.jump(*y, f, loops, true).map(Stmt::new)),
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
    fn jump(&mut self, y: u32, f: Option<u32>, loops: &mut [Frame], retreat: bool) -> Option<StmtKind> {
        if f == Some(y) {
            return None;
        }
        let innermost = loops.iter().rposition(|l| l.head.is_some());
        if let Some(i) = innermost {
            if loops[i].head == Some(y) {
                return Some(StmtKind::Continue(None));
            }
            if loops[i].after == Some(y) {
                return Some(StmtKind::Break(None));
            }
        }
        for i in (0..loops.len()).rev() {
            let frame = &mut loops[i];
            match frame.head {
                Some(_) if Some(i) == innermost => {}
                Some(h) if h == y || frame.after == Some(y) => {
                    self.labels.insert(h);
                    self.labelled += 1;
                    let l = Some(self.label(h));
                    return Some(if h == y {
                        StmtKind::Continue(l)
                    } else {
                        StmtKind::Break(l)
                    });
                }
                None if frame.after == Some(y) => {
                    frame.used = true;
                    self.block_breaks += 1;
                    return Some(StmtKind::Break(Some(self.label(y))));
                }
                _ => {}
            }
        }
        self.labels.insert(y);
        self.gotos += 1;
        let kind = if retreat {
            Jump::Retreat
        } else if self.inside.last().is_some_and(|l| !l.contains(&y)) {
            Jump::Exit
        } else {
            Jump::Forward
        };
        self.targets.push((y, kind));
        Some(StmtKind::Goto(self.label(y)))
    }

    /// Turns origin marks into labels where a jump names the vertex: on the outermost statement
    /// that starts its code.
    fn place_labels(&self, stmts: &mut [Stmt], done: &mut BTreeSet<u32>) {
        for s in stmts {
            if let Some(v) = s.label.as_deref().and_then(|m| m.strip_prefix(ORIGIN)) {
                let v: u32 = v.parse().unwrap();
                s.label = (self.labels.contains(&v) && done.insert(v)).then(|| self.label(v));
            } else if let (Some(l), StmtKind::Block(b)) = (&mut s.label, &mut s.kind)
                && let Some(&(_, y)) = self.blocks.iter().find(|(name, _)| name == l)
                && self.labels.contains(&y)
            {
                // The code after the block has that label for its own jumps.
                let own = format!("{l}_end");
                rename_breaks(b, l, &own);
                *l = own;
            }
            match &mut s.kind {
                StmtKind::If(_, a, b) => {
                    self.place_labels(&mut a.stmts, done);
                    if let Some(b) = b {
                        self.place_labels(&mut b.stmts, done);
                    }
                }
                StmtKind::Loop(b) | StmtKind::While(_, b) | StmtKind::Block(b) => self.place_labels(&mut b.stmts, done),
                _ => {}
            }
        }
    }
}

/// Renames the `break`s out of the block labelled `from`.
fn rename_breaks(b: &mut Block, from: &str, to: &str) {
    for s in &mut b.stmts {
        if let StmtKind::Break(Some(l)) = &mut s.kind
            && l == from
        {
            *l = to.to_owned();
        }
        for inner in s.kind.blocks_mut() {
            rename_breaks(inner, from, to);
        }
    }
}

/// Adds the vertices whose code `code` places.
fn vertices(code: &[S], out: &mut BTreeSet<u32>) {
    for s in code {
        match s {
            S::Stmt(x) => {
                out.insert(*x);
            }
            S::If(x, a, b) => {
                out.insert(*x);
                vertices(a, out);
                vertices(b, out);
            }
            S::Loop(x, body) => {
                out.insert(*x);
                vertices(body, out);
            }
            S::Block(body) => vertices(body, out),
            S::Br(_) | S::Cont(_) | S::Goto(_) | S::Exit(_) => {}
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
