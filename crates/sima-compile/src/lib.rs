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
use sima::ast::{Assign, Callee, Cond, File, Function, LetCall, NodeExpr, Place, Stmt, StmtKind};
use sima::lower::{Exit, V};
use sima::print::Span;
pub use sima::program::Program;
use simantics_asm::operands::{EXPRESSION, Expr, ExprOp};
use simantics_asm::owner::{DataRef, LITERAL, STACK_ID};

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
pub fn compile_file(file: &File, tree: &dyn Program) -> Result<Vec<Compiled>, Error> {
    let own: HashMap<&str, u16> = file
        .functions
        .iter()
        .filter_map(|f| Some((f.name.as_str(), f.header.id?)))
        .collect();
    struct Own<'a> {
        own: HashMap<&'a str, u16>,
        rest: &'a dyn Program,
    }
    impl Program for Own<'_> {
        fn context(&self) -> simantics_asm::Context<'_> {
            self.rest.context()
        }
        fn tree_named(&self, name: &str) -> Option<u16> {
            self.own.get(name).copied().or_else(|| self.rest.tree_named(name))
        }
        fn results(&self, tree: u16) -> Option<Vec<u16>> {
            self.rest.results(tree)
        }
        fn callee_yields(&self, tree: u16) -> Option<bool> {
            self.rest.callee_yields(tree)
        }
        fn wrapper(&self, name: &str) -> Option<std::sync::Arc<sima::wrapper::Wrapper>> {
            self.rest.wrapper(name)
        }
    }
    let resolve = Own { own, rest: tree };
    file.functions.iter().map(|f| compile(f, &resolve)).collect()
}

/// Compiles one function.
pub fn compile(f: &Function, tree: &dyn Program) -> Result<Compiled, Error> {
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
fn lower(f: &Function, tree: &dyn Program, slots: &[u16], skip: &[bool]) -> Result<(Vec<Node>, Vec<Span>), String> {
    lower_with(f, tree, slots, skip, &[]).map(|(n, s, _)| (n, s))
}

/// Which `for` loops, in lowering order, need no reset: every write of the stack object that
/// reaches them is `stack.id = 0`.
fn resets_to_drop(f: &Function, tree: &dyn Program, slots: &[u16], skip: &[bool]) -> Result<Vec<bool>, String> {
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
            e.op == ExprOp::Assign && e.lhs == DataRef::new(STACK_ID, 0) && e.rhs == DataRef::new(LITERAL, 0)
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
    tree: &dyn Program,
    slots: &[u16],
    skip: &[bool],
    elide: &[bool],
) -> Result<Lowered, String> {
    let lw = sima::lower::lower(
        f,
        &mut Encoder {
            tree,
            slots,
            skip,
            elide,
        },
    )?;
    finish(lw)
}

/// A lowered node: the node, the index it's anchored at, and its source span.
#[derive(Debug, Clone, Copy)]
struct N {
    op: Op,
    anchor: Option<u32>,
    span: Option<(u32, u32)>,
}

/// Lowers to encoded nodes.
struct Encoder<'a> {
    tree: &'a dyn Program,
    slots: &'a [u16],
    /// Variables whose `let` emits no node.
    skip: &'a [bool],
    /// Per `for` loop, in lowering order, whether its reset is left out.
    elide: &'a [bool],
}

impl Encoder<'_> {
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
        e.push.yields(e.yields, |id| self.tree.callee_yields(id))
    }
}

impl sima::lower::Emit for Encoder<'_> {
    type Node = N;

    fn node(&mut self, e: &NodeExpr) -> Result<N, String> {
        let op = encode::node(e, &|n| self.tree.tree_named(n), self.slots)?;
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
        Ok(N {
            op,
            anchor: marks.anchor,
            span: e.origin().span,
        })
    }

    fn assign(&mut self, a: &Assign) -> N {
        N {
            op: encode::assign(a, self.slots),
            anchor: None,
            span: a.at.0.span,
        }
    }

    fn emits_let(&self, var: u16) -> bool {
        !self.skip[var as usize]
    }

    fn results(&self, l: &LetCall) -> Result<Vec<u16>, String> {
        let NodeExpr::Call(call) = &l.call else {
            return Err("results come from a call of a function".to_owned());
        };
        match &call.callee {
            Callee::Method { .. } => call.dynamic.0.as_ref().map(|d| d.results.clone()),
            Callee::Id(id) => self.tree.results(*id),
            Callee::Name(n) => self.tree.tree_named(n).and_then(|id| self.tree.results(id)),
        }
        .ok_or_else(|| "the callee's results aren't known".to_owned())
    }

    fn emits_reset(&self, index: usize) -> bool {
        self.elide.get(index) != Some(&true)
    }
}

/// Resolves jumps, merges identical nodes and lays the nodes out; with the source spans
/// of each node.
/// Fuses each `x += 1` (or `-= 1`) that only leads on to `x < y` (or `x > y`) into the one
/// node `++x < y` (or `--x > y`) where that does the same
/// ([`simantics_ir::semantics::fuse_step`]).
fn fuse_steps(lw: &mut sima::lower::Lowered<N>) {
    let entry = lw.entry;
    let mut preds = vec![0usize; lw.v.len()];
    preds[entry] += 1;
    for v in &lw.v {
        if let V::Node { t, f, .. } = *v {
            preds[t] += 1;
            preds[f] += 1;
        }
    }
    for u in 0..lw.v.len() {
        let V::Node {
            node: N { op, .. },
            t: v,
            ..
        } = lw.v[u]
        else {
            continue;
        };
        let V::Node {
            node: N {
                op: next, anchor: None, ..
            },
            t,
            f,
        } = lw.v[v]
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
                ExprOp::Ge | ExprOp::Le => cmp.op.negated().expect("an ordering"),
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
        if let V::Node {
            node: N { op, .. },
            t: ut,
            f: uf,
        } = &mut lw.v[u]
        {
            op.operands = fused.encode();
            (*ut, *uf) = (t, f);
        }
        preds[v] = 0;
    }
}

fn finish(mut lw: sima::lower::Lowered<N>) -> Result<Lowered, String> {
    let entry = lw.entry;
    // Every node's targets land on nodes or exits.
    for i in 0..lw.v.len() {
        if let V::Node { t, f, .. } = lw.v[i] {
            let (t, f) = (lw.resolve(t)?, lw.resolve(f)?);
            if let V::Node { t: nt, f: nf, .. } = &mut lw.v[i] {
                (*nt, *nf) = (t, f);
            }
        }
    }
    let mut entry = lw.resolve(entry)?;
    // A tree needs a node: a body that only returns runs a comparison that holds.
    if !matches!(lw.v[entry], V::Node { .. }) {
        let zero = DataRef::new(LITERAL, 0);
        let op = encode::assign(
            &sima::ast::Assign {
                lhs: zero.into(),
                op: ExprOp::Eq,
                rhs: zero.into(),
                at: Default::default(),
            },
            &[],
        );
        entry = lw.add(V::Node {
            node: N {
                op,
                anchor: None,
                span: None,
            },
            t: entry,
            f: entry,
        });
    }
    lw.entry = entry;
    fuse_steps(&mut lw);
    // Merge identical nodes until none are left, so copied tails become one.
    let mut canon: Vec<usize> = (0..lw.v.len()).collect();
    loop {
        let mut seen: HashMap<(Op, usize, usize), usize> = HashMap::new();
        let mut changed = false;
        for i in 0..lw.v.len() {
            if canon[i] != i {
                continue;
            }
            if let V::Node {
                node: N { op, anchor: None, .. },
                t,
                f,
            } = &lw.v[i]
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
    let mut seen = vec![false; lw.v.len()];
    let mut stack = vec![entry];
    while let Some(x) = stack.pop() {
        if seen[x] {
            continue;
        }
        seen[x] = true;
        if let V::Node { t, f, .. } = lw.v[x] {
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
        if let V::Node {
            node: N { anchor: Some(a), .. },
            ..
        } = lw.v[x]
        {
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
        match lw.v[v] {
            V::Exit(Exit::True) => 0xFFFD,
            V::Exit(Exit::False) => 0xFFFE,
            V::Exit(Exit::Error) => 0xFFFC,
            V::Exit(Exit::FallOff) => count as u16,
            _ => index[&v] as u16,
        }
    };
    let mut spans: Vec<Span> = (0..lw.v.len())
        .filter_map(|i| match lw.v[i] {
            V::Node {
                node: N {
                    span: Some((start, end)),
                    ..
                },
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
        .map(|x| match x.map(|x| &lw.v[x]) {
            Some(V::Node {
                node: N { op, .. },
                t,
                f,
            }) => Node {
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
    let resets = lw
        .resets
        .iter()
        .map(|r| r.and_then(|v| index.get(&canon[v]).copied()))
        .collect();
    Ok((nodes, spans, resets))
}
