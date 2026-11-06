//! Whether a compiled tree does what the original does (`docs/sima-design.md`, "Round trip"):
//! from node 0, both run the same nodes in the same order, edge for edge, over the edges the
//! original can take. Nodes are compared as the game reads them: comparisons up to negation
//! with swapped edges, primitives by the fields their handlers read and the bits `unknown`
//! carries, calls by the arguments the callee can read. Locals compare up to renaming: two
//! locals read as the same operand must hold what the same pairs of nodes wrote, or both the
//! entry value.

use std::collections::{BTreeSet, HashMap, HashSet};

use plumb_resources::bhav::{Bhav, Target};
use simantics_asm::operands::CallArgs;
use simantics_asm::owner::{DataRef, LITERAL, LOCAL};
use simantics_asm::prim::{Kind, Value};
use simantics_ir::cfg::Exit;
use simantics_ir::dataflow::{Flow, dead_stores};
use simantics_ir::semantics::FalseExit;
use simantics_ir::{Node, Op, Slot, Tree, effects};

/// The locals paired up while walking the two trees, for [`same_values`].
#[derive(Default)]
struct Rename {
    /// The state being compared.
    state: usize,
    /// (state, original's local, compiled tree's local) for each operand pair.
    pairs: Vec<(usize, u16, u16)>,
}

impl Rename {
    /// Whether `x` in the original and `y` in the compiled tree can be the same value: equal,
    /// or two locals, which [`same_values`] checks later.
    fn same(&mut self, _i: u16, x: DataRef, _j: u16, y: DataRef) -> bool {
        match (x.owner == LOCAL, y.owner == LOCAL) {
            (true, true) => {
                self.pairs.push((self.state, x.value, y.value));
                true
            }
            (false, false) => x == y,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum To {
    Node(u16),
    Exit(Exit),
}

fn to(t: Target) -> To {
    match t {
        Target::Node(i) => To::Node(i),
        Target::True => To::Exit(Exit::True),
        Target::False => To::Exit(Exit::False),
        Target::Error => To::Exit(Exit::Error),
        Target::Invalid(raw) if raw >= 0xFFFB => To::Exit(Exit::Error),
        Target::Invalid(_) => To::Exit(Exit::Invalid),
    }
}

/// Checks `compiled` against `original`; `callee_args` is the parameter count of the tree a
/// call reaches, when known. The error says where they first differ.
pub fn equivalent(original: &Bhav, compiled: &Bhav, callee_args: &dyn Fn(u16) -> Option<u8>) -> Result<(), String> {
    let (a, b) = (Tree::from_bhav(original), Tree::from_bhav(compiled));
    if (original.arg_count, original.local_count, original.tree_type)
        != (compiled.arg_count, compiled.local_count, compiled.tree_type)
    {
        return Err("the header's counts differ".to_owned());
    }
    if a.nodes.is_empty() {
        return Ok(());
    }
    // The walk's states: a node of each tree, compared as a pair.
    let mut rename = Rename::default();
    let mut states: Vec<(u16, u16)> = Vec::new();
    let mut index: HashMap<(u16, u16), usize> = HashMap::new();
    let mut swaps: Vec<bool> = Vec::new();
    // Per state, the states its true and false edges lead to.
    let mut edges: Vec<[Option<usize>; 2]> = Vec::new();
    let mut seen = HashSet::new();
    // Stores nothing observes, which either tree may leave out.
    let dead = |t: &Tree| {
        let fx: Vec<_> = t
            .nodes
            .iter()
            .map(|n| {
                let args = match n.op {
                    Op::Call { tree, .. } => callee_args(tree),
                    _ => None,
                };
                effects(n, args)
            })
            .collect();
        dead_stores(t, &Flow::new(t, &fx, |_| None))
    };
    let (dead_a, dead_b) = (dead(&a), dead(&b));
    let past = |t: &Tree, dead: &[bool], mut at: To| {
        let mut seen = HashSet::new();
        while let To::Node(i) = at
            && dead[i as usize]
            && seen.insert(i)
        {
            at = to(t.nodes[i as usize].on_true);
        }
        at
    };
    let start = (
        past(&a, &dead_a, leading_zeros(&a, original.local_count)),
        past(&b, &dead_b, leading_zeros(&b, compiled.local_count)),
    );
    let mut work: Vec<(Option<usize>, bool, To, To)> = vec![(None, true, start.0, start.1)];
    while let Some((from, on_true, x, y)) = work.pop() {
        if let (To::Node(i), To::Node(j)) = (x, y) {
            let p = *index.entry((i, j)).or_insert_with(|| {
                states.push((i, j));
                swaps.push(false);
                edges.push([None, None]);
                states.len() - 1
            });
            if let Some(f) = from {
                edges[f][usize::from(!on_true)] = Some(p);
            }
        }
        if !seen.insert((x, y)) {
            continue;
        }
        match (x, y) {
            (To::Node(i), To::Node(j)) => {
                let p = index[&(i, j)];
                let (n, m) = (&a.nodes[i as usize], &b.nodes[j as usize]);
                let args = match n.op {
                    Op::Call { tree, .. } => callee_args(tree),
                    _ => None,
                };
                rename.state = p;
                let swap = same(n, m, args, (i, j), &mut rename).map_err(|e| format!("node {i}: {e}"))?;
                swaps[p] = swap;
                let (mt, mf) = if swap {
                    (m.on_false, m.on_true)
                } else {
                    (m.on_true, m.on_false)
                };
                let live = effects(n, args).false_exit;
                if live != FalseExit::Always {
                    work.push((
                        Some(p),
                        true,
                        past(&a, &dead_a, to(n.on_true)),
                        past(&b, &dead_b, to(mt)),
                    ));
                }
                if live != FalseExit::Never {
                    work.push((
                        Some(p),
                        false,
                        past(&a, &dead_a, to(n.on_false)),
                        past(&b, &dead_b, to(mf)),
                    ));
                }
            }
            (To::Exit(e), To::Exit(f)) if e == f => {}
            (x, y) => return Err(format!("{x:?} where the original goes, {y:?} in the compiled tree")),
        }
    }
    same_values(&a, &b, callee_args, &states, &swaps, &edges, &rename.pairs)
}

/// Where a tree goes after the zero writes to locals it starts with, which change nothing:
/// locals start at 0. A `let mut x = 0;` the compiler drops is one.
fn leading_zeros(t: &Tree, locals: u8) -> To {
    let mut at = To::Node(0);
    let mut seen = HashSet::new();
    while let To::Node(i) = at
        && seen.insert(i)
    {
        let n = &t.nodes[i as usize];
        match n.op {
            Op::Expr(e)
                if e.op == 0x05
                    && e.lhs.owner == LOCAL
                    && e.lhs.value < u16::from(locals)
                    && e.rhs == DataRef::new(LITERAL, 0) =>
            {
                at = to(n.on_true);
            }
            _ => break,
        }
    }
    at
}

/// Whether every pair of locals read together holds the same value: over the walk's states,
/// the same states' writes (or the entry value) reach both.
fn same_values(
    a: &Tree,
    b: &Tree,
    callee_args: &dyn Fn(u16) -> Option<u8>,
    states: &[(u16, u16)],
    swaps: &[bool],
    edges: &[[Option<usize>; 2]],
    pairs: &[(usize, u16, u16)],
) -> Result<(), String> {
    if pairs.is_empty() {
        return Ok(());
    }
    let flow = |t: &Tree| {
        let fx: Vec<_> = t
            .nodes
            .iter()
            .map(|n| {
                let args = match n.op {
                    Op::Call { tree, .. } => callee_args(tree),
                    _ => None,
                };
                effects(n, args)
            })
            .collect();
        Flow::new(t, &fx, |_| None)
    };
    let (fa, fb) = (flow(a), flow(b));
    const ENTRY: usize = usize::MAX;
    // The writes of `slot` reaching each state, on one side of the walk.
    let reach = |compiled: bool, slot: Slot| -> Vec<BTreeSet<usize>> {
        let mut r: Vec<Option<BTreeSet<usize>>> = vec![None; states.len()];
        r[0] = Some(BTreeSet::from([ENTRY]));
        let mut work = vec![0];
        while let Some(p) = work.pop() {
            let (i, j) = states[p];
            let node = if compiled {
                &fb.nodes[j as usize]
            } else {
                &fa.nodes[i as usize]
            };
            let here = r[p].clone().unwrap_or_default();
            for (k, next) in edges[p].iter().enumerate() {
                let Some(q) = *next else { continue };
                // The compiled node's own edge, when its edges are swapped.
                let its_true = (k == 0) != (compiled && swaps[p]);
                let writes = node.defs.contains(slot) || its_true && node.defs_on_true.contains(slot);
                let mut out = if writes { BTreeSet::new() } else { here.clone() };
                if writes || node.may_defs.contains(slot) {
                    out.insert(p);
                }
                let old = r[q].get_or_insert_with(BTreeSet::new);
                let before = old.len();
                old.extend(out);
                if old.len() != before || before == 0 {
                    work.push(q);
                }
            }
        }
        r.into_iter().map(Option::unwrap_or_default).collect()
    };
    let mut memo: HashMap<(bool, u16), Vec<BTreeSet<usize>>> = HashMap::new();
    for &(p, x, y) in pairs {
        let (i, j) = states[p];
        // A pair only one side reads is a write there, which later reads check.
        let reads =
            fa.nodes[i as usize].uses.contains(Slot::Local(x)) && fb.nodes[j as usize].uses.contains(Slot::Local(y));
        if !reads {
            continue;
        }
        let ra = memo.entry((false, x)).or_insert_with(|| reach(false, Slot::Local(x)))[p].clone();
        let rb = &memo.entry((true, y)).or_insert_with(|| reach(true, Slot::Local(y)))[p];
        if ra != *rb {
            return Err(format!(
                "node {i}: local[{x}] doesn't hold what local[{y}] holds in the compiled tree"
            ));
        }
    }
    Ok(())
}

/// Whether two nodes do the same, and whether the second's edges are swapped.
fn same(n: &Node, m: &Node, callee_args: Option<u8>, (i, j): (u16, u16), r: &mut Rename) -> Result<bool, String> {
    match (&n.op, &m.op) {
        (Op::Expr(x), Op::Expr(y)) => {
            let (x, sx) = canonical(*x);
            let (y, sy) = canonical(*y);
            if x.op != y.op || !r.same(i, x.lhs, j, y.lhs) || !r.same(i, x.rhs, j, y.rhs) {
                return Err(format!("`{x}` became `{y}`"));
            }
            Ok(sx != sy)
        }
        (Op::Call { tree: t, args: x }, Op::Call { tree: u, args: y }) => {
            if t != u {
                return Err(format!("a call of 0x{t:04X} became one of 0x{u:04X}"));
            }
            let (xs, ys) = (slots(x, &n.operands), slots(y, &m.operands));
            match (xs, ys) {
                (Slots::Temps, Slots::Temps) | (Slots::Params, Slots::Params) => Ok(false),
                (Slots::List(xs), Slots::List(ys)) => {
                    let read = callee_args.map_or(8, |c| c as usize);
                    for k in 0..read.min(8) {
                        match (xs[k], ys[k]) {
                            (Some(a), Some(b)) if r.same(i, a, j, b) => {}
                            (a, b) if a == b => {}
                            (a, b) => return Err(format!("argument {k}: {a:?} became {b:?}")),
                        }
                    }
                    Ok(false)
                }
                _ => Err(format!("the arguments `{x}` became `{y}`")),
            }
        }
        (Op::Prim(p), Op::Prim(q)) if p.opcode == q.opcode => {
            for (f, v) in p.fields.iter().zip(&p.values).filter(|(f, _)| !f.ignored) {
                let w = q
                    .fields
                    .iter()
                    .zip(&q.values)
                    .find(|(g, _)| g.name == f.name)
                    .map(|(_, w)| w);
                let same = match (v.as_ref(), w.and_then(|w| w.as_ref())) {
                    (Some(Value::Ref(x)), Some(Value::Ref(y))) => r.same(i, *x, j, *y),
                    (Some(Value::Refs(x)), Some(Value::Refs(y))) => {
                        x.len() == y.len() && x.iter().zip(y).all(|(x, y)| r.same(i, *x, j, *y))
                    }
                    (Some(Value::Num(x)), Some(Value::Num(y))) if matches!(f.kind, Kind::Fixed(LOCAL, _)) => {
                        r.same(i, DataRef::new(LOCAL, *x as u16), j, DataRef::new(LOCAL, *y as u16))
                    }
                    (v, w) => v == w,
                };
                if !same {
                    return Err(format!("`{}`: {v:?} became {w:?}", f.name));
                }
            }
            let (pu, qu) = (
                p.unknown_mask(n.version, &n.operands),
                q.unknown_mask(m.version, &m.operands),
            );
            if (0..16).any(|i| n.operands[i] & pu[i] != m.operands[i] & qu[i]) {
                return Err("the bits `unknown` carries differ".to_owned());
            }
            Ok(false)
        }
        (Op::Other(0x0A), Op::Other(0x0A)) => Ok(false),
        (Op::Other(x), Op::Other(y)) if x == y && n.operands == m.operands => Ok(false),
        _ => Err(format!("opcode 0x{:02X} became 0x{:02X}", n.opcode, m.opcode)),
    }
}

/// A comparison as `>`, `<` or `==`, and whether that negates it.
fn canonical(e: simantics_asm::operands::Expr) -> (simantics_asm::operands::Expr, bool) {
    let flipped = match e.op {
        0x0E => 0x01,
        0x0F => 0x00,
        0x10 => 0x02,
        _ => return (e, false),
    };
    (simantics_asm::operands::Expr { op: flipped, ..e }, true)
}

enum Slots {
    Temps,
    Params,
    /// What each of the eight parameters gets.
    List([Option<DataRef>; 8]),
}

fn slots(args: &CallArgs, ops: &[u8; 16]) -> Slots {
    match args {
        CallArgs::Temps => Slots::Temps,
        CallArgs::Params => Slots::Params,
        CallArgs::Values(_) => {
            // Parameters past the fourth get 0.
            let mut s = [Some(DataRef::new(LITERAL, 0)); 8];
            for (i, slot) in s.iter_mut().enumerate().take(4) {
                *slot = Some(DataRef::new(
                    ops[3 * i],
                    u16::from_le_bytes([ops[3 * i + 1], ops[3 * i + 2]]),
                ));
            }
            Slots::List(s)
        }
        CallArgs::Literals(_) => {
            let mut s = [None; 8];
            for (i, slot) in s.iter_mut().enumerate() {
                *slot = Some(DataRef::new(LITERAL, u16::from_le_bytes([ops[2 * i], ops[2 * i + 1]])));
            }
            Slots::List(s)
        }
    }
}
