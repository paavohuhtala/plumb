//! Sima's core language to BHAVs (`docs/sima-reference.md`, "Lowering"): each node expression
//! and assignment becomes one node, conditions become edges, and the layout puts the entry at
//! node 0 and every anchored node at its index. Identical nodes with identical targets are
//! merged, so tails the decompiler copied become one again. Each compiled node maps back to
//! the source spans it came from.

mod encode;
pub mod equiv;
mod inline;
mod vars;

use std::collections::HashMap;

use plumb_resources::bhav::{Bhav, FILENAME_LEN, Node};
use sima::ast::{Assign, Block, Callee, Cond, File, Function, NodeExpr, OnFalse, Otherwise, Place, Stmt, StmtKind};
use sima::print::Span;
use simantics_asm::operands::{EXPRESSION, Expr};
use simantics_asm::owner::{DataRef, LITERAL, STACK_ID, TEMP};

pub use encode::Op;

/// A node expression as the node it lowers to, without its targets; a call names its tree by
/// ID.
pub fn encode(e: &NodeExpr) -> Result<Op, String> {
    encode::node(e, &|_| None, &[])
}

/// The format the compiler writes.
pub const FORMAT: u16 = 0x8009;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub function: String,
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.function, self.message)
    }
}

/// A compiled function.
#[derive(Debug, Clone)]
pub struct Compiled {
    pub id: u16,
    pub bhav: Bhav,
    /// For each node, the source text it was compiled from, as the parser's spans give it;
    /// a node merged from several copies has a span for each. Sorted by position.
    pub spans: Vec<Span>,
}

/// Compiles every function of a file. `tree` resolves a callee's name to its ID when the file
/// doesn't declare it.
pub fn compile_file(file: &File, tree: &dyn Callees) -> Result<Vec<Compiled>, Error> {
    let own: HashMap<&str, u16> = file
        .functions
        .iter()
        .filter_map(|f| Some((f.name.as_str(), f.header.id?)))
        .collect();
    struct Own<'a> {
        own: HashMap<&'a str, u16>,
        rest: &'a dyn Callees,
    }
    impl Callees for Own<'_> {
        fn tree(&self, name: &str) -> Option<u16> {
            self.own.get(name).copied().or_else(|| self.rest.tree(name))
        }
        fn results(&self, tree: u16) -> Option<Vec<u16>> {
            self.rest.results(tree)
        }
        fn yields(&self, tree: u16) -> Option<bool> {
            self.rest.yields(tree)
        }
        fn wrapper(&self, name: &str) -> Option<std::sync::Arc<sima::wrapper::Wrapper>> {
            self.rest.wrapper(name)
        }
    }
    let resolve = Own { own, rest: tree };
    file.functions.iter().map(|f| compile(f, &resolve)).collect()
}

/// What the compiler knows of the functions a function calls.
pub trait Callees {
    /// The tree a function name stands for.
    fn tree(&self, name: &str) -> Option<u16>;
    /// The result temps, in order, of the tree a call of `tree` reaches.
    fn results(&self, _tree: u16) -> Option<Vec<u16>> {
        None
    }
    /// Whether the tree a call of `tree` reaches can yield, where that is known.
    fn yields(&self, _tree: u16) -> Option<bool> {
        None
    }
    /// The `#[inline]` wrapper a name stands for, where no tree has the name.
    fn wrapper(&self, _name: &str) -> Option<std::sync::Arc<sima::wrapper::Wrapper>> {
        None
    }
}

impl<F: Fn(&str) -> Option<u16>> Callees for F {
    fn tree(&self, name: &str) -> Option<u16> {
        self(name)
    }
}

/// Compiles one function.
pub fn compile(f: &Function, tree: &dyn Callees) -> Result<Compiled, Error> {
    let err = |message: String| Error {
        function: f.name.clone(),
        message,
    };
    let id = f
        .header
        .id
        .ok_or_else(|| err("no tree ID: write `#[bhav(0x…)]`".to_owned()))?;
    let expanded = inline::expand(f, tree).map_err(err)?;
    let f = &*expanded;
    let skip = zero_lets(f);
    let slots = if f.vars.is_empty() {
        Vec::new()
    } else {
        vars::allocate(f, &skip, &|slots| lower(f, tree, slots, &skip)).map_err(err)?
    };
    let elide = resets_to_drop(f, tree, &slots, &skip).map_err(err)?;
    let (nodes, spans, _) = lower_with(f, tree, &slots, &skip, &elide).map_err(err)?;
    let name = f.header.name.clone().unwrap_or_else(|| f.name.as_bytes().to_vec());
    let mut filename = [0u8; FILENAME_LEN];
    let len = name.len().min(FILENAME_LEN - 1);
    filename[..len].copy_from_slice(&name[..len]);
    let local_count = slots
        .iter()
        .map(|&s| s + 1)
        .max()
        .unwrap_or(0)
        .max(f.header.locals as u16);
    Ok(Compiled {
        id,
        bhav: Bhav {
            filename,
            format: FORMAT,
            tree_type: f.header.tree_type,
            arg_count: f.params.len() as u8,
            local_count: u8::try_from(local_count).map_err(|_| err("more than 255 locals".to_owned()))?,
            header_flag: f.header.header_flag,
            tree_version: f.header.tree_version,
            cache_flags: Some(f.header.cache_flags),
            nodes,
            trailing: Vec::new(),
        },
        spans,
    })
}

/// The variables of the function's leading `let mut x = 0;` statements, which emit no node:
/// locals start at 0. They emit theirs when the first node after them is anchored past 0.
fn zero_lets(f: &Function) -> Vec<bool> {
    let mut skip = vec![false; f.vars.len()];
    for s in &f.body.stmts {
        if first_anchor(s).is_some_and(|a| a != 0) {
            return vec![false; f.vars.len()];
        }
        match &s.kind {
            StmtKind::Let(v, init) if s.label.is_none() => {
                if let Some(a) = init {
                    if a.rhs != Place::Ref(DataRef::new(LITERAL, 0)) {
                        break;
                    }
                    skip[*v as usize] = true;
                }
            }
            _ => break,
        }
    }
    skip
}

/// The anchor of the first node a statement runs.
fn first_anchor(s: &Stmt) -> Option<u32> {
    fn of(e: &NodeExpr) -> Option<u32> {
        match e {
            NodeExpr::Call(c) => c.marks.anchor,
            NodeExpr::Intrinsic(i) => i.marks.anchor,
            _ => None,
        }
    }
    fn first(c: &Cond) -> Option<&NodeExpr> {
        match c {
            Cond::Node(e) => Some(e),
            Cond::Not(c) => first(c),
            Cond::And(v) | Cond::Or(v) => first(v.first()?),
            Cond::True | Cond::False | Cond::Values(_) | Cond::Chance(_) => None,
        }
    }
    match &s.kind {
        StmtKind::Eval(e, _) => of(e),
        StmtKind::LetPrim(_, i) => i.marks.anchor,
        StmtKind::LetCall(l) => of(&l.call),
        StmtKind::If(c, ..) | StmtKind::While(c, _) | StmtKind::Assert(c) | StmtKind::Return(c) => {
            first(c).and_then(of)
        }
        StmtKind::Loop(b) | StmtKind::Block(b) => b.stmts.first().and_then(first_anchor),
        _ => None,
    }
}

/// The function's nodes with variables in `slots`, and their source spans.
fn lower(f: &Function, tree: &dyn Callees, slots: &[u16], skip: &[bool]) -> Result<(Vec<Node>, Vec<Span>), String> {
    lower_with(f, tree, slots, skip, &[]).map(|(n, s, _)| (n, s))
}

/// Which `for` loops, in lowering order, need no reset: every write of the stack object that
/// reaches them is `stack.id = 0`.
fn resets_to_drop(f: &Function, tree: &dyn Callees, slots: &[u16], skip: &[bool]) -> Result<Vec<bool>, String> {
    let (nodes, _, resets) = lower_with(f, tree, slots, skip, &[])?;
    if resets.is_empty() {
        return Ok(Vec::new());
    }
    let bhav = Bhav {
        filename: [0; FILENAME_LEN],
        format: FORMAT,
        tree_type: f.header.tree_type,
        arg_count: f.params.len() as u8,
        local_count: 255,
        header_flag: 0,
        tree_version: 0,
        cache_flags: None,
        nodes,
        trailing: Vec::new(),
    };
    let t = simantics_ir::Tree::from_bhav(&bhav);
    let fx: Vec<_> = t.nodes.iter().map(|n| simantics_ir::effects(n, None)).collect();
    let flow = simantics_ir::dataflow::Flow::new(&t, &fx, |_| None);
    let reach = simantics_ir::dataflow::reaching(&t, &flow);
    let zero = |m: usize| match t.nodes[m].op {
        simantics_ir::Op::Expr(e) => {
            e.op == 0x05 && e.lhs == DataRef::new(STACK_ID, 0) && e.rhs == DataRef::new(LITERAL, 0)
        }
        _ => false,
    };
    Ok(resets
        .iter()
        .map(|r| {
            r.is_some_and(|r| {
                let mut defs = reach.of(r, simantics_ir::Slot::StackObject).peekable();
                defs.peek().is_some()
                    && defs.all(|d| {
                        matches!(d.site, simantics_ir::dataflow::Site::Node(m) if m as usize != r && zero(m as usize))
                    })
            })
        })
        .collect())
}

/// Nodes, their spans, and each `for` loop's reset node in lowering order.
type Lowered = (Vec<Node>, Vec<Span>, Vec<Option<usize>>);

/// The nodes, their spans, and each `for` loop's reset node (in lowering order), leaving out
/// the resets `elide` marks.
fn lower_with(
    f: &Function,
    tree: &dyn Callees,
    slots: &[u16],
    skip: &[bool],
    elide: &[bool],
) -> Result<Lowered, String> {
    let mut lw = Lower {
        elide,
        resets: Vec::new(),
        v: vec![
            V::Exit(Exit::True),
            V::Exit(Exit::False),
            V::Exit(Exit::Error),
            V::Exit(Exit::FallOff),
            V::End,
        ],
        labels: HashMap::new(),
        loops: Vec::new(),
        tree,
        slots,
        skip,
    };
    let entry = lw.block(&f.body, END)?;
    lw.finish(entry)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Exit {
    True,
    False,
    Error,
    FallOff,
}

#[derive(Debug, Clone)]
enum V {
    /// A join or a label: goes on to the vertex it names, once known.
    Nop(Option<usize>),
    Node {
        op: Op,
        anchor: Option<u32>,
        t: usize,
        f: usize,
        span: Option<(u32, u32)>,
    },
    Exit(Exit),
    /// Past the end of the function body.
    End,
}

const TRUE: usize = 0;
const FALSE: usize = 1;
const ERROR: usize = 2;
const FALL_OFF: usize = 3;
const END: usize = 4;

struct Lower<'a> {
    v: Vec<V>,
    labels: HashMap<String, usize>,
    /// Enclosing loops and blocks: label, a loop's head, the vertex after it.
    loops: Vec<(Option<String>, Option<usize>, usize)>,
    tree: &'a dyn Callees,
    /// Per `for` loop, in lowering order, whether its reset is left out.
    elide: &'a [bool],
    /// Per `for` loop, its reset's vertex.
    resets: Vec<Option<usize>>,
    slots: &'a [u16],
    /// Variables whose `let` emits no node.
    skip: &'a [bool],
}

impl Lower<'_> {
    fn add(&mut self, v: V) -> usize {
        self.v.push(v);
        self.v.len() - 1
    }

    fn node(&mut self, e: &NodeExpr, t: usize, f: usize) -> Result<usize, String> {
        let op = encode::node(e, &|n| self.tree.tree(n), self.slots)?;
        let marks = match e {
            NodeExpr::Call(c) => c.marks,
            NodeExpr::Intrinsic(i) => i.marks,
            _ => Default::default(),
        };
        match (self.yields(&op), marks.awaits) {
            (Some(true), false) => return Err("this can yield, so it's written with `await`".to_owned()),
            (Some(false), true) => return Err("this can't yield, so it takes no `await`".to_owned()),
            _ => {}
        }
        let anchor = marks.anchor;
        Ok(self.add(V::Node {
            op,
            anchor,
            t,
            f,
            span: e.origin().span,
        }))
    }

    /// Whether a node can suspend the thread, where that is known
    /// ([`simantics_ir::semantics::Push::yields`]).
    fn yields(&self, op: &encode::Op) -> Option<bool> {
        if op.opcode == EXPRESSION {
            return Some(false);
        }
        let node = simantics_ir::Node {
            opcode: op.opcode,
            version: op.version,
            op: simantics_ir::Op::decode(op.opcode, op.version, &op.operands, FORMAT),
            on_true: plumb_resources::bhav::Target::True,
            on_false: plumb_resources::bhav::Target::False,
            operands: op.operands,
        };
        let e = simantics_ir::effects(&node, None);
        e.push.yields(e.yields, |id| self.tree.yields(id))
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

    fn stmt(&mut self, s: &Stmt, next: usize) -> Result<usize, String> {
        let entry = match &s.kind {
            StmtKind::Assign(a) => self.add(V::Node {
                op: encode::assign(a, self.slots),
                anchor: None,
                t: next,
                f: ERROR,
                span: a.at.0.span,
            }),
            StmtKind::Let(v, Some(a)) if !self.skip[*v as usize] => self.add(V::Node {
                op: encode::assign(a, self.slots),
                anchor: None,
                t: next,
                f: ERROR,
                span: a.at.0.span,
            }),
            StmtKind::Let(..) => next,
            StmtKind::LetCall(l) => {
                let NodeExpr::Call(call) = &l.call else {
                    return Err("results come from a call of a function".to_owned());
                };
                let temps = match &call.callee {
                    Callee::Method { .. } => call.dynamic.0.as_ref().map(|d| d.results.clone()),
                    Callee::Id(id) => self.tree.results(*id),
                    Callee::Name(n) => self.tree.tree(n).and_then(|id| self.tree.results(id)),
                }
                .ok_or_else(|| "the callee's results aren't known".to_owned())?;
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
                        op: 0x05,
                        rhs: Place::Ref(DataRef::new(TEMP, t)),
                        at: b.at,
                    };
                    copies = self.add(V::Node {
                        op: encode::assign(&a, self.slots),
                        anchor: None,
                        t: copies,
                        f: ERROR,
                        span: b.at.0.span,
                    });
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
                self.loops.push((s.label.clone(), Some(head), next));
                let body = self.block(b, head);
                self.loops.pop();
                let body = body?;
                let start = match &s.kind {
                    StmtKind::While(c, _) => self.cond(c, body, next)?,
                    _ => body,
                };
                self.v[head] = V::Nop(Some(start));
                head
            }
            StmtKind::For(fr) => {
                let head = self.add(V::Nop(None));
                self.loops.push((s.label.clone(), Some(head), next));
                let body = self.block(&fr.body, head);
                self.loops.pop();
                let test = self.node(&fr.search, body?, next)?;
                self.v[head] = V::Nop(Some(test));
                if self.elide.get(self.resets.len()) == Some(&true) {
                    self.resets.push(None);
                    head
                } else {
                    let reset = self.add(V::Node {
                        op: encode::assign(&fr.init, self.slots),
                        anchor: None,
                        t: head,
                        f: ERROR,
                        span: fr.init.at.0.span,
                    });
                    self.resets.push(Some(reset));
                    reset
                }
            }
            StmtKind::Block(b) => {
                self.loops.push((s.label.clone(), None, next));
                let body = self.block(b, next);
                self.loops.pop();
                body?
            }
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
                if matches!(self.v[at], V::Nop(Some(_))) {
                    return Err(format!("label '{l} is defined twice"));
                }
                self.v[at] = V::Nop(Some(entry));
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
        if let Some(&at) = self.labels.get(l) {
            return at;
        }
        let at = self.add(V::Nop(None));
        self.labels.insert(l.to_owned(), at);
        at
    }

    fn cond(&mut self, c: &Cond, t: usize, f: usize) -> Result<usize, String> {
        Ok(match c {
            Cond::True => t,
            Cond::False => f,
            Cond::Values(v) => {
                let mut next = t;
                for a in v.iter().rev().filter(|a| a.lhs != a.rhs) {
                    next = self.add(V::Node {
                        op: encode::assign(a, self.slots),
                        anchor: None,
                        t: next,
                        f: ERROR,
                        span: a.at.0.span,
                    });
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

    /// The vertex a jump to `at` lands on: a node or an exit.
    fn resolve(&self, mut at: usize) -> Result<usize, String> {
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

    /// Resolves jumps, merges identical nodes and lays the nodes out; with the source spans
    /// of each node.
    /// Fuses each `x += 1` (or `-= 1`) that only leads on to `x < y` (or `x > y`) into the one
    /// node `++x < y` (or `--x > y`) where that does the same
    /// ([`simantics_ir::semantics::fuse_step`]).
    fn fuse_steps(&mut self, entry: usize) {
        let mut preds = vec![0usize; self.v.len()];
        preds[entry] += 1;
        for v in &self.v {
            if let V::Node { t, f, .. } = *v {
                preds[t] += 1;
                preds[f] += 1;
            }
        }
        for u in 0..self.v.len() {
            let V::Node { op, t: v, .. } = self.v[u] else { continue };
            let V::Node {
                op: next,
                anchor: None,
                t,
                f,
                ..
            } = self.v[v]
            else {
                continue;
            };
            if v == u || preds[v] != 1 || op.opcode != EXPRESSION || next.opcode != EXPRESSION {
                continue;
            }
            let (step, cmp) = (Expr::decode(&op.operands), Expr::decode(&next.operands));
            // `x >= y` with its edges swapped is `x < y`, and `x <= y` is `x > y`.
            let negated = Expr {
                op: match cmp.op {
                    0x0E => 0x01,
                    0x0F => 0x00,
                    _ => cmp.op,
                },
                ..cmp
            };
            let (fused, t, f) = match simantics_ir::semantics::fuse_step(step, cmp) {
                Some(fused) => (fused, t, f),
                None => match simantics_ir::semantics::fuse_step(step, negated) {
                    Some(fused) if negated != cmp => (fused, f, t),
                    _ => continue,
                },
            };
            if let V::Node { op, t: ut, f: uf, .. } = &mut self.v[u] {
                op.operands = fused.encode();
                (*ut, *uf) = (t, f);
            }
            preds[v] = 0;
        }
    }

    fn finish(mut self, entry: usize) -> Result<Lowered, String> {
        // Every node's targets land on nodes or exits.
        for i in 0..self.v.len() {
            if let V::Node { t, f, .. } = self.v[i] {
                let (t, f) = (self.resolve(t)?, self.resolve(f)?);
                if let V::Node { t: nt, f: nf, .. } = &mut self.v[i] {
                    (*nt, *nf) = (t, f);
                }
            }
        }
        let mut entry = self.resolve(entry)?;
        // A tree needs a node: a body that only returns runs a comparison that holds.
        if !matches!(self.v[entry], V::Node { .. }) {
            let zero = DataRef::new(LITERAL, 0);
            let op = encode::assign(
                &sima::ast::Assign {
                    lhs: zero.into(),
                    op: 0x02,
                    rhs: zero.into(),
                    at: Default::default(),
                },
                &[],
            );
            entry = self.add(V::Node {
                op,
                anchor: None,
                t: entry,
                f: entry,
                span: None,
            });
        }
        self.fuse_steps(entry);
        // Merge identical nodes until none are left, so copied tails become one.
        let mut canon: Vec<usize> = (0..self.v.len()).collect();
        loop {
            let mut seen: HashMap<(Op, usize, usize), usize> = HashMap::new();
            let mut changed = false;
            for i in 0..self.v.len() {
                if canon[i] != i {
                    continue;
                }
                if let V::Node {
                    op, anchor: None, t, f, ..
                } = &self.v[i]
                {
                    let key = (*op, canon[*t], canon[*f]);
                    match seen.get(&key) {
                        Some(&j) => {
                            canon[i] = j;
                            changed = true;
                        }
                        None => {
                            seen.insert(key, i);
                        }
                    }
                }
            }
            if !changed {
                break;
            }
            for i in 0..canon.len() {
                let mut c = canon[i];
                while canon[c] != c {
                    c = canon[c];
                }
                canon[i] = c;
            }
        }
        let entry = canon[entry];
        // Reachable nodes in depth-first order, true edges first.
        let mut order = Vec::new();
        let mut seen = vec![false; self.v.len()];
        let mut stack = vec![entry];
        while let Some(x) = stack.pop() {
            if seen[x] {
                continue;
            }
            seen[x] = true;
            if let V::Node { t, f, .. } = self.v[x] {
                order.push(x);
                stack.push(canon[f]);
                stack.push(canon[t]);
            }
        }
        // The entry at 0, anchored nodes at their indices, the rest in order in the gaps.
        let mut index: HashMap<usize, usize> = HashMap::new();
        let mut taken: Vec<Option<usize>> = Vec::new();
        fn place(
            taken: &mut Vec<Option<usize>>,
            index: &mut HashMap<usize, usize>,
            at: usize,
            x: usize,
        ) -> Result<(), String> {
            if taken.len() <= at {
                taken.resize(at + 1, None);
            }
            if taken[at].is_some() {
                return Err(format!("two nodes are anchored at @n{at}"));
            }
            taken[at] = Some(x);
            index.insert(x, at);
            Ok(())
        }
        let max = sima::ast::MAX_NODES;
        for &x in &order {
            if let V::Node { anchor: Some(a), .. } = self.v[x] {
                if a as usize >= max {
                    return Err(format!(
                        "anchor @n{a} is past @n{}, the last node a tree can have",
                        max - 1
                    ));
                }
                if x == entry && a != 0 {
                    return Err(format!("the first node is anchored at @n{a}, not @n0"));
                }
                place(&mut taken, &mut index, a as usize, x)?;
            }
        }
        if !index.contains_key(&entry) {
            place(&mut taken, &mut index, 0, entry)
                .map_err(|_| "another node is anchored at @n0, where the first node goes".to_owned())?;
        }
        let mut free = 0;
        for &x in &order {
            if index.contains_key(&x) {
                continue;
            }
            while taken.get(free).is_some_and(Option::is_some) {
                free += 1;
            }
            place(&mut taken, &mut index, free, x)?;
        }
        let count = taken.len();
        if count > max {
            return Err(format!("{count} nodes; a tree has at most {max}"));
        }
        let target = |v: usize| -> u16 {
            let v = canon[v];
            match self.v[v] {
                V::Exit(Exit::True) => 0xFFFD,
                V::Exit(Exit::False) => 0xFFFE,
                V::Exit(Exit::Error) => 0xFFFC,
                V::Exit(Exit::FallOff) => count as u16,
                _ => index[&v] as u16,
            }
        };
        let mut spans: Vec<Span> = (0..self.v.len())
            .filter_map(|i| match self.v[i] {
                V::Node {
                    span: Some((start, end)),
                    ..
                } => Some(Span {
                    node: *index.get(&canon[i])? as u16,
                    start,
                    end,
                }),
                _ => None,
            })
            .collect();
        spans.sort_by_key(|s| (s.start, s.node));
        spans.dedup();
        let nodes = taken
            .iter()
            .map(|x| match x.map(|x| &self.v[x]) {
                Some(V::Node { op, t, f, .. }) => Node {
                    opcode: op.opcode,
                    true_target: target(*t),
                    false_target: target(*f),
                    node_version: op.version,
                    operands: op.operands,
                },
                // A gap below an anchored node: never run.
                _ => Node {
                    opcode: EXPRESSION,
                    true_target: 0xFFFC,
                    false_target: 0xFFFC,
                    node_version: 0,
                    operands: [0; 16],
                },
            })
            .collect();
        let resets = self
            .resets
            .iter()
            .map(|r| r.and_then(|v| index.get(&canon[v]).copied()))
            .collect();
        Ok((nodes, spans, resets))
    }
}
