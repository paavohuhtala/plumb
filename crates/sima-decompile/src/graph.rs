//! The graph the structurer works on. Each vertex is a node, or several nodes joined into one
//! short-circuit condition. A vertex is either a statement with one way on, or a branch.

use plumb_resources::bhav::Target;
use simantics_ir::cfg::{self, Exit, Succ};
use simantics_ir::semantics::FalseExit;
use simantics_ir::{Effects, Op, Tree};

/// Where an edge goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum To {
    V(u32),
    True,
    False,
    Error,
    /// A target past the last node: error 1104.
    FallOff,
}

impl To {
    pub fn of(t: Target) -> Self {
        match t {
            Target::Node(i) => Self::V(i as u32),
            Target::True => Self::True,
            Target::False => Self::False,
            Target::Error => Self::Error,
            Target::Invalid(raw) if raw >= 0xFFFB => Self::Error,
            Target::Invalid(_) => Self::FallOff,
        }
    }

    pub fn vertex(self) -> Option<u32> {
        match self {
            Self::V(v) => Some(v),
            _ => None,
        }
    }
}

/// Whether a node can take its true and its false edge.
pub fn live(e: &Effects) -> (bool, bool) {
    match e.false_exit {
        FalseExit::Never => (true, false),
        FalseExit::Always => (false, true),
        _ => (true, true),
    }
}

/// How a statement vertex continues: the node, then its one way on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stmt {
    /// An assignment, which always exits true.
    Assign,
    /// `f();`: a false exit takes the Error exit, or never happens.
    Eval,
    /// `f()?;`: a false exit returns false.
    Try,
    /// `_ = e;`: either exit goes on.
    Ignore,
    /// `assert c;`, or `assert !c;` when `negated`.
    Assert { negated: bool },
}

/// A short-circuit condition over nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    Leaf(u32),
    Not(Box<Cond>),
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
}

impl Cond {
    pub fn leaves(&self, out: &mut Vec<u32>) {
        match self {
            Self::Leaf(n) => out.push(*n),
            Self::Not(c) => c.leaves(out),
            Self::And(a, b) | Self::Or(a, b) => {
                a.leaves(out);
                b.leaves(out);
            }
        }
    }

    fn negate(self) -> Self {
        match self {
            Self::Not(c) => *c,
            c => Self::Not(Box::new(c)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Stmt(Stmt, u32),
    Branch(Cond),
}

#[derive(Debug, Clone)]
pub struct Vertex {
    pub kind: Kind,
    /// One way on for a statement; true then false for a branch.
    pub succ: Vec<To>,
    pub dead: bool,
}

impl Vertex {
    /// The first node the vertex runs.
    pub fn node(&self) -> u32 {
        match &self.kind {
            Kind::Stmt(_, n) => *n,
            Kind::Branch(c) => {
                let mut v = Vec::new();
                c.leaves(&mut v);
                v[0]
            }
        }
    }

    pub fn nodes(&self) -> Vec<u32> {
        match &self.kind {
            Kind::Stmt(_, n) => vec![*n],
            Kind::Branch(c) => {
                let mut v = Vec::new();
                c.leaves(&mut v);
                v
            }
        }
    }
}

#[derive(Clone)]
pub struct Graph {
    pub v: Vec<Vertex>,
    /// Nodes no live edge reaches from the entry.
    /// Nodes unreachable from node 0, which the code leaves out.
    pub dropped: Vec<u16>,
    /// Node copies made by tail duplication.
    pub copies: usize,
}

/// Tails of at most this many nodes are copied rather than jumped to.
const TAIL_NODES: usize = 3;

impl Graph {
    /// One vertex per node, with the edges it can take. `stops` marks nodes that must not be
    /// copied.
    pub fn new(tree: &Tree, effects: &[Effects], stops: &[bool]) -> Self {
        let v = tree
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let (t, f) = (To::of(n.on_true), To::of(n.on_false));
                let (live_t, live_f) = live(&effects[i]);
                let i = i as u32;
                let assign = matches!(&n.op, Op::Expr(e) if !e.op.compares() && !matches!(e.op, sima::ast::ExprOp::IncLt | sima::ast::ExprOp::DecGt));
                let compare = matches!(n.op, Op::Expr(_)) && !assign;
                let (kind, succ) = if assign {
                    (Kind::Stmt(Stmt::Assign, i), vec![t])
                } else if !live_f || f == To::Error && t != To::Error {
                    (
                        Kind::Stmt(
                            if compare {
                                Stmt::Assert { negated: false }
                            } else {
                                Stmt::Eval
                            },
                            i,
                        ),
                        vec![t],
                    )
                } else if !live_t || t == f {
                    (Kind::Stmt(Stmt::Ignore, i), vec![f])
                } else if t == To::Error {
                    (Kind::Stmt(Stmt::Assert { negated: true }, i), vec![f])
                } else if f == To::False && !compare && matches!(t, To::V(_)) {
                    (Kind::Stmt(Stmt::Try, i), vec![t])
                } else {
                    (Kind::Branch(Cond::Leaf(i)), vec![t, f])
                };
                Vertex {
                    kind,
                    succ,
                    dead: false,
                }
            })
            .collect();
        let mut g = Self {
            v,
            dropped: Vec::new(),
            copies: 0,
        };
        if g.v.is_empty() {
            return g;
        }
        g.prune();
        g.dropped = (0..g.v.len()).filter(|&i| g.v[i].dead).map(|i| i as u16).collect();
        g.collapse();
        g.duplicate_tails(stops);
        g.collapse();
        g
    }

    /// Marks vertices the entry doesn't reach as dead.
    fn prune(&mut self) {
        let mut seen = vec![false; self.v.len()];
        let mut stack = vec![0u32];
        seen[0] = true;
        while let Some(x) = stack.pop() {
            for t in self.v[x as usize].succ.clone() {
                if let To::V(y) = t
                    && !seen[y as usize]
                {
                    seen[y as usize] = true;
                    stack.push(y);
                }
            }
        }
        for (v, s) in self.v.iter_mut().zip(seen) {
            if !s {
                v.dead = true;
            }
        }
    }

    pub fn preds(&self) -> Vec<usize> {
        let mut p = vec![0; self.v.len()];
        for v in self.v.iter().filter(|v| !v.dead) {
            for t in &v.succ {
                if let To::V(y) = t {
                    p[*y as usize] += 1;
                }
            }
        }
        p
    }

    /// Joins branches into short-circuit conditions: A→{B, Y} and B→{X, Y}, where A is B's only
    /// predecessor, become one branch A→{X, Y}.
    fn collapse(&mut self) {
        loop {
            let preds = self.preds();
            let mut changed = false;
            for a in 0..self.v.len() {
                if self.v[a].dead || !matches!(self.v[a].kind, Kind::Branch(_)) {
                    continue;
                }
                let (at, af) = (self.v[a].succ[0], self.v[a].succ[1]);
                for (side, b) in [(true, at), (false, af)] {
                    let Some(b) = b.vertex() else { continue };
                    let b = b as usize;
                    if b == a || b == 0 || preds[b] != 1 || !matches!(self.v[b].kind, Kind::Branch(_)) {
                        continue;
                    }
                    let (bt, bf) = (self.v[b].succ[0], self.v[b].succ[1]);
                    let other = if side { af } else { at };
                    let Kind::Branch(cb) = self.v[b].kind.clone() else {
                        unreachable!()
                    };
                    let Kind::Branch(ca) = self.v[a].kind.clone() else {
                        unreachable!()
                    };
                    let joined = match (side, bt == other, bf == other) {
                        // A true → B; A false and B false meet: A && B.
                        (true, _, true) => Some((Cond::And(Box::new(ca), Box::new(cb)), bt, af)),
                        (true, true, _) => Some((Cond::And(Box::new(ca), Box::new(cb.negate())), bf, af)),
                        // A false → B; A true and B true meet: A || B.
                        (false, true, _) => Some((Cond::Or(Box::new(ca), Box::new(cb)), at, bf)),
                        (false, _, true) => Some((Cond::Or(Box::new(ca), Box::new(cb.negate())), at, bt)),
                        _ => None,
                    };
                    if let Some((c, t, f)) = joined {
                        self.v[a].kind = Kind::Branch(c);
                        self.v[a].succ = vec![t, f];
                        self.v[b].dead = true;
                        changed = true;
                        break;
                    }
                }
                if changed {
                    break;
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// The straight run from `y` that ends only in exits, if it is short enough to copy.
    fn tail(&self, y: u32, stops: &[bool]) -> Option<Vec<u32>> {
        let mut run = Vec::new();
        let mut nodes = 0;
        let mut x = y;
        loop {
            let v = &self.v[x as usize];
            let ns = v.nodes();
            nodes += ns.len();
            if nodes > TAIL_NODES || ns.iter().any(|&n| stops[n as usize]) || run.contains(&x) {
                return None;
            }
            run.push(x);
            match (&v.kind, &v.succ[..]) {
                (_, succ) if succ.iter().all(|t| t.vertex().is_none()) => return Some(run),
                (Kind::Stmt(..), [To::V(next)]) => x = *next,
                _ => return None,
            }
        }
    }

    /// Copies short tails that end in exits into each predecessor, as a compiler duplicates a
    /// `return` tail instead of jumping to it.
    fn duplicate_tails(&mut self, stops: &[bool]) {
        let preds = self.preds();
        for y in 1..self.v.len() as u32 {
            if self.v[y as usize].dead || preds[y as usize] < 2 {
                continue;
            }
            let Some(run) = self.tail(y, stops) else { continue };
            let mut first = true;
            for p in 0..self.v.len() {
                if self.v[p].dead {
                    continue;
                }
                for k in 0..self.v[p].succ.len() {
                    if self.v[p].succ[k] != To::V(y) {
                        continue;
                    }
                    if first {
                        first = false;
                        continue;
                    }
                    // Copy the run, last vertex first, so each copy points at the next copy.
                    let mut next: Option<u32> = None;
                    for &x in run.iter().rev() {
                        let mut c = self.v[x as usize].clone();
                        if let Some(n) = next {
                            c.succ = vec![To::V(n)];
                        }
                        self.copies += c.nodes().len();
                        self.v.push(c);
                        next = Some(self.v.len() as u32 - 1);
                    }
                    self.v[p].succ[k] = To::V(next.unwrap());
                }
            }
        }
    }

    /// Merge vertices small enough to copy into their predecessors: single statements outside
    /// `stops`.
    pub fn small_merges(&self, stops: &[bool]) -> Vec<u32> {
        let preds = self.preds();
        (1..self.v.len() as u32)
            .filter(|&y| {
                let v = &self.v[y as usize];
                !v.dead && preds[y as usize] >= 2 && matches!(v.kind, Kind::Stmt(_, n) if !stops[n as usize])
            })
            .collect()
    }

    /// Gives every predecessor of `y` but the first its own copy of `y`.
    pub fn split(&mut self, y: u32) {
        let mut first = true;
        for p in 0..self.v.len() {
            if self.v[p].dead {
                continue;
            }
            for k in 0..self.v[p].succ.len() {
                if self.v[p].succ[k] != To::V(y) {
                    continue;
                }
                if std::mem::take(&mut first) {
                    continue;
                }
                let c = self.v[y as usize].clone();
                self.copies += c.nodes().len();
                self.v.push(c);
                self.v[p].succ[k] = To::V(self.v.len() as u32 - 1);
            }
        }
    }

    /// The control-flow graph over vertices, for dominators and loops.
    pub fn cfg(&self) -> cfg::Graph {
        let succ = self
            .v
            .iter()
            .map(|v| {
                if v.dead {
                    return Vec::new();
                }
                v.succ
                    .iter()
                    .map(|t| match t {
                        To::V(y) => Succ::Node(*y),
                        To::True => Succ::Exit(Exit::True),
                        To::False => Succ::Exit(Exit::False),
                        To::Error => Succ::Exit(Exit::Error),
                        To::FallOff => Succ::Exit(Exit::Invalid),
                    })
                    .collect()
            })
            .collect();
        cfg::Graph { succ }
    }
}
