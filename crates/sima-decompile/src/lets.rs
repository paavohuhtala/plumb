//! Locals as variables (`docs/sima-design.md`, "Decompiler", level 2): each def–use web of a
//! local becomes a `let`. The declaration goes in the innermost block holding every use, at the
//! first statement that does; it moves out of a loop that carries the value from one iteration
//! to the next. Where that first statement assigns the variable and runs before every other use,
//! it becomes `let x = v`; otherwise the declaration is `let mut x;`. A web the entry value
//! reaches starts the function as `let mut x = 0;`. In a tree that can yield, a variable live
//! at a stop point keeps its slot with `#[slot(n)]`.

use std::collections::{BTreeMap, HashMap};

use sima::ast::{
    Assign, Block, DataRef, DefSite, ExprOp, Function, Meta, NodeExpr, OnFalse, Origin, Place, Stmt, StmtKind, Var,
};
use simantics_asm::owner::{LITERAL, LOCAL};
use simantics_ir::dataflow::{Flow, Site, SlotSet, liveness, reaching, webs};
use simantics_ir::{Effects, Slot, Tree};

/// A statement's position: alternately a statement index and, for a statement with blocks, which
/// block (0 the body or `then`, 1 the `else`). A block's tail condition is the index past its
/// last statement.
type Path = Vec<usize>;

/// Leaves out the statements that only store into a local nothing reads again
/// ([`simantics_ir::dataflow::dead_stores`]), all their copies, unless labelled.
/// Returns the nodes left out.
pub fn drop_dead_stores(f: &mut Function, tree: &Tree, fx: &[Effects]) -> Vec<u16> {
    if tree.nodes.is_empty() {
        return Vec::new();
    }
    let flow = Flow::new(tree, fx, |_| None);
    let dead = simantics_ir::dataflow::dead_stores(tree, &flow);
    fn drop(b: &mut Block, dead: &[bool], out: &mut Vec<u16>) {
        // Node 0 stays: the next node may be anchored elsewhere.
        b.stmts.retain(|s| match &s.kind {
            StmtKind::Assign(a) if s.label.is_none() => match a.at.0.node {
                Some(n) if n != 0 && dead[n as usize] => {
                    out.push(n);
                    false
                }
                _ => true,
            },
            _ => true,
        });
        for s in &mut b.stmts {
            for inner in s.kind.blocks_mut() {
                drop(inner, dead, out);
            }
        }
    }
    let mut out = Vec::new();
    drop(&mut f.body, &dead, &mut out);
    out.sort_unstable();
    out.dedup();
    out
}

pub fn introduce(f: &mut Function, tree: &Tree, fx: &[Effects], yields: &[bool]) {
    // Locals picked at run time could be any variable's.
    let dynamic = fx
        .iter()
        .any(|e| e.reads.contains(&Slot::AnyLocal) || e.writes.iter().any(|(s, _)| *s == Slot::AnyLocal));
    if dynamic || tree.nodes.is_empty() {
        return;
    }
    let flow = Flow::new(tree, fx, |_| None);
    // Locals past the tree's count raise error 8; they stay raw.
    let w = webs(
        tree,
        &flow,
        |s| matches!(s, Slot::Local(i) if i < u16::from(tree.locals)),
    );
    if w.entry.is_empty() {
        return;
    }
    let n = w.entry.len();
    let mut slot = vec![0u16; n];
    let mut entry_web: HashMap<u16, usize> = HashMap::new();
    for (&(_, s), &k) in &w.at {
        if let Slot::Local(i) = s {
            slot[k] = i;
            if w.entry[k] {
                entry_web.insert(i, k);
            }
        }
    }
    let live = liveness(&flow, SlotSet::EMPTY);
    let reach = reaching(tree, &flow);
    // Whether web `k` is live on entry to node `h`.
    let live_at = |h: usize, k: usize| {
        let s = Slot::Local(slot[k]);
        live.live_in[h].contains(s)
            && reach.of(h, s).any(|d| match d.site {
                Site::Entry => entry_web.get(&slot[k]) == Some(&k),
                Site::Node(m) => w.at.get(&(m, s)) == Some(&k),
            })
    };

    // Locals become variables, by web; a slot some use of which no web covers (out of range,
    // or after a node that always raises an error) stays raw throughout.
    let web_of = |at: Origin, r: DataRef| {
        at.node
            .and_then(|node| w.at.get(&(node as u32, Slot::Local(r.value))).copied())
    };
    let mut raw = std::collections::BTreeSet::new();
    f.body.clone().visit_places(&mut |at, p| {
        if let Place::Ref(r) = *p
            && r.owner == LOCAL
            && web_of(at, r).is_none()
        {
            raw.insert(r.value);
        }
    });
    wide_slots(&f.body, &mut raw);
    let mut used = vec![false; n];
    f.body.visit_places(&mut |at, p| {
        if let Place::Ref(r) = *p
            && r.owner == LOCAL
            && !raw.contains(&r.value)
            && let Some(k) = web_of(at, r)
        {
            *p = Place::Var(k as u16);
            used[k] = true;
        }
    });

    // Where each variable occurs, and how often each node appears.
    let mut occurs: Vec<Vec<Path>> = vec![Vec::new(); n];
    let mut copies: HashMap<u16, usize> = HashMap::new();
    collect(&f.body, &mut Vec::new(), &mut occurs, &mut copies);

    // Stop points' live variables keep their slots.
    let mut pinned = vec![false; n];
    if yields.iter().any(|&y| y) {
        for s in (0..tree.nodes.len()).filter(|&s| yields[s]) {
            let out = live.live_out(&flow, s);
            for (k, p) in pinned.iter_mut().enumerate() {
                let defined_here = w.at.get(&(s as u32, Slot::Local(slot[k]))) == Some(&k);
                *p |= out.contains(Slot::Local(slot[k])) && (live_at(s, k) || defined_here);
            }
        }
    }

    // Each web's defining nodes, for `mut`.
    let mut defs: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, node) in flow.nodes.iter().enumerate() {
        for s in (node.defs | node.defs_on_true | node.may_defs).iter() {
            if let Some(&k) = w.at.get(&(i as u32, s)) {
                defs[k].push(i as u32);
            }
        }
    }

    // (block path, statement index, web, initialised in place)
    let mut decls: Vec<(Path, usize, usize, bool)> = Vec::new();
    for k in (0..n).filter(|&k| used[k] && !occurs[k].is_empty()) {
        if w.entry[k] {
            decls.push((Vec::new(), 0, k, false));
            continue;
        }
        let (mut block, mut first) = common_block(&occurs[k]);
        // Out of every loop that carries the value round.
        let mut carried = false;
        while let Some((loop_at, head)) = innermost_loop(&f.body, &block)
            && head.is_some_and(|h| live_at(h as usize, k))
        {
            carried = true;
            first = block[loop_at];
            block.truncate(loop_at);
        }
        let init = !carried
            && first_assigns(&f.body, &block, first, k)
            && !has_labels(block_at(&f.body, &block))
            && first_node(&f.body, &block, first).is_some_and(|n| copies.get(&n) == Some(&1));
        decls.push((block, first, k, init));
    }

    // Declarations, last position first so indices stay put.
    // At one position, the assignment becomes a `let` before anything is inserted there.
    decls.sort_by(|a, b| (&b.0, b.1, b.3).cmp(&(&a.0, a.1, a.3)));
    let mutable: Vec<bool> = (0..n).map(|k| defs[k].len() > 1 || w.entry[k]).collect();
    let mut init_of = vec![false; n];
    for (path, at, k, init) in decls {
        let b = block_at_mut(&mut f.body, &path);
        if init && let StmtKind::Assign(a) = b.stmts[at].kind {
            b.stmts[at].kind = StmtKind::Let(k as u16, Some(a));
            init_of[k] = true;
        } else if init && let StmtKind::Eval(NodeExpr::Intrinsic(i), OnFalse::Error) = &b.stmts[at].kind {
            b.stmts[at].kind = StmtKind::LetPrim(k as u16, Box::new(i.clone()));
            init_of[k] = true;
        } else {
            let value = w.entry[k].then(|| Assign {
                lhs: Place::Var(k as u16),
                op: ExprOp::Assign,
                rhs: Place::Ref(DataRef::new(LITERAL, 0)),
                at: Meta(Origin::default()),
            });
            b.stmts.insert(at, Stmt::new(StmtKind::Let(k as u16, value)));
        }
    }

    // Numbered and named in the order they're declared.
    let mut order: Vec<u16> = Vec::new();
    lets_in(&f.body, &mut order);
    let mut renumber = vec![0u16; n];
    for (i, &k) in order.iter().enumerate() {
        renumber[k as usize] = i as u16;
    }
    let mut per_slot: BTreeMap<u16, usize> = BTreeMap::new();
    f.vars = order
        .iter()
        .map(|&k| {
            let k = k as usize;
            let seen = per_slot.entry(slot[k]).or_default();
            *seen += 1;
            let name = match *seen {
                1 => format!("local{}", slot[k]),
                m => format!("local{}_{m}", slot[k]),
            };
            let site = match (w.entry[k], w.first[k]) {
                (false, Some(n)) => DefSite::Node(n as u16),
                _ => DefSite::Entry,
            };
            Var {
                name,
                mutable: mutable[k] || !init_of[k],
                slot: pinned[k].then_some(slot[k]),
                ty: None,
                web: Meta(Some((slot[k], site))),
            }
        })
        .collect();
    renumber_vars(&mut f.body, &renumber);
}

/// The slots `wide(…)` assignments use: a local and the one after it, which no variable can
/// stand for.
fn wide_slots(b: &Block, raw: &mut std::collections::BTreeSet<u16>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Assign(a) if a.op == ExprOp::Wide => {
                for p in [a.lhs, a.rhs] {
                    if let Place::Ref(r) = p
                        && r.owner == LOCAL
                    {
                        raw.extend([r.value, r.value.wrapping_add(1)]);
                    }
                }
            }
            StmtKind::If(_, a, b) => {
                wide_slots(a, raw);
                if let Some(b) = b {
                    wide_slots(b, raw);
                }
            }
            StmtKind::Loop(b) | StmtKind::While(_, b) | StmtKind::Block(b) => wide_slots(b, raw),
            _ => {}
        }
    }
}

/// Every variable's occurrences, and each node's number of appearances.
fn collect(b: &Block, path: &mut Path, occurs: &mut [Vec<Path>], copies: &mut HashMap<u16, usize>) {
    let mut note = |at: usize, own: Vec<u16>, origins: Vec<Origin>, occurs: &mut [Vec<Path>]| {
        let mut p = path.clone();
        p.push(at);
        for k in own {
            occurs[k as usize].push(p.clone());
        }
        for o in origins.into_iter().filter_map(|o| o.node) {
            *copies.entry(o).or_default() += 1;
        }
    };
    for (i, s) in b.stmts.iter().enumerate() {
        let mut origins = Vec::new();
        stmt_origins(s, &mut origins);
        note(i, own_vars(s), origins, occurs);
    }
    if let Some(t) = &b.tail {
        let mut origins = Vec::new();
        t.origins(&mut origins);
        note(b.stmts.len(), cond_vars(t), origins, occurs);
    }
    for (i, s) in b.stmts.iter().enumerate() {
        let blocks: Vec<&Block> = match &s.kind {
            StmtKind::If(_, then, otherwise) => std::iter::once(then).chain(otherwise.as_ref()).collect(),
            StmtKind::While(_, body) | StmtKind::Loop(body) | StmtKind::Block(body) => vec![body],
            _ => Vec::new(),
        };
        for (k, inner) in blocks.into_iter().enumerate() {
            path.extend([i, k]);
            collect(inner, path, occurs, copies);
            path.truncate(path.len() - 2);
        }
    }
}

/// The variables a statement's own node expressions use, not those of its blocks.
fn own_vars(s: &Stmt) -> Vec<u16> {
    match &s.kind {
        StmtKind::If(c, ..) | StmtKind::While(c, _) => cond_vars(c),
        StmtKind::Loop(_) | StmtKind::Block(_) => Vec::new(),
        _ => {
            let mut v = Vec::new();
            Block::new(vec![s.clone()]).visit_places(&mut |_, p| {
                if let Place::Var(k) = p {
                    v.push(*k);
                }
            });
            v
        }
    }
}

fn cond_vars(c: &sima::ast::Cond) -> Vec<u16> {
    let mut v = Vec::new();
    c.clone().visit_places(&mut |_, p| {
        if let Place::Var(k) = p {
            v.push(*k);
        }
    });
    v
}

/// The origins of a statement's own node expressions, not those of its blocks.
fn stmt_origins(s: &Stmt, out: &mut Vec<Origin>) {
    match &s.kind {
        StmtKind::Assign(a) | StmtKind::Let(_, Some(a)) => out.push(a.at.0),
        StmtKind::Eval(e, _) => out.push(e.origin()),
        StmtKind::LetPrim(_, i) => out.push(i.at.0),
        StmtKind::Assert(c) | StmtKind::Return(c) | StmtKind::If(c, ..) | StmtKind::While(c, _) => c.origins(out),
        _ => {}
    }
}

/// The innermost block holding every path, and the first of its statements on one.
fn common_block(paths: &[Path]) -> (Path, usize) {
    let mut prefix = paths[0].clone();
    for p in &paths[1..] {
        let same = prefix.iter().zip(p).take_while(|(a, b)| a == b).count();
        prefix.truncate(same);
    }
    // Paths end in a statement index, at odd lengths: an odd prefix is one statement they all
    // run in.
    if prefix.len() % 2 == 1 {
        let first = prefix.pop().unwrap();
        (prefix, first)
    } else {
        let first = paths.iter().map(|p| p[prefix.len()]).min().unwrap();
        (prefix, first)
    }
}

/// The innermost loop enclosing the block at `path`: where its statement index sits in the path,
/// and the first node it runs.
fn innermost_loop(body: &Block, path: &Path) -> Option<(usize, Option<u16>)> {
    let mut found = None;
    let mut b = body;
    let mut i = 0;
    while i + 1 < path.len() {
        let s = &b.stmts[path[i]];
        match &s.kind {
            StmtKind::Loop(inner) => {
                found = Some((i, first_node_block(inner)));
                b = inner;
            }
            StmtKind::While(c, inner) => {
                let mut o = Vec::new();
                c.origins(&mut o);
                found = Some((i, o.first().and_then(|o| o.node)));
                b = inner;
            }
            StmtKind::Block(inner) => b = inner,
            StmtKind::If(_, then, otherwise) => {
                b = if path[i + 1] == 0 {
                    then
                } else {
                    otherwise.as_ref().expect("an else")
                };
            }
            _ => unreachable!("a statement with blocks"),
        }
        i += 2;
    }
    found
}

/// The first node a block runs.
fn first_node_block(b: &Block) -> Option<u16> {
    for s in &b.stmts {
        let mut o = Vec::new();
        stmt_origins(s, &mut o);
        if let Some(n) = o.first().and_then(|o| o.node) {
            return Some(n);
        }
        match &s.kind {
            StmtKind::Loop(inner) | StmtKind::Block(inner) => return first_node_block(inner),
            StmtKind::Let(_, None) => continue,
            _ => return None,
        }
    }
    let mut o = Vec::new();
    b.tail.as_ref()?.origins(&mut o);
    o.first().and_then(|o| o.node)
}

fn block_at<'a>(body: &'a Block, path: &[usize]) -> &'a Block {
    let mut b = body;
    for step in path.chunks(2) {
        b = match &b.stmts[step[0]].kind {
            StmtKind::If(_, then, otherwise) => {
                if step[1] == 0 {
                    then
                } else {
                    otherwise.as_ref().expect("an else")
                }
            }
            StmtKind::Loop(inner) | StmtKind::While(_, inner) | StmtKind::Block(inner) => inner,
            _ => unreachable!("a statement with blocks"),
        };
    }
    b
}

fn block_at_mut<'a>(body: &'a mut Block, path: &[usize]) -> &'a mut Block {
    let mut b = body;
    for step in path.chunks(2) {
        b = match &mut b.stmts[step[0]].kind {
            StmtKind::If(_, then, otherwise) => {
                if step[1] == 0 {
                    then
                } else {
                    otherwise.as_mut().expect("an else")
                }
            }
            StmtKind::Loop(inner) | StmtKind::While(_, inner) | StmtKind::Block(inner) => inner,
            _ => unreachable!("a statement with blocks"),
        };
    }
    b
}

/// Whether statement `at` of the block plainly assigns variable `k`, with nothing else of the
/// block reading it before.
fn first_assigns(body: &Block, path: &[usize], at: usize, k: usize) -> bool {
    let b = block_at(body, path);
    let k = k as u16;
    match b.stmts.get(at).map(|s| &s.kind) {
        Some(StmtKind::Assign(a)) => a.op == ExprOp::Assign && a.lhs == Place::Var(k) && a.rhs != Place::Var(k),
        // `k = prim(…)` whose arguments don't read `k`.
        Some(StmtKind::Eval(NodeExpr::Intrinsic(i), OnFalse::Error)) if i.out == Some(Place::Var(k)) => {
            let mut reads = false;
            let mut args = i.clone();
            args.out = None;
            args.visit_places(&mut |_, p| reads |= *p == Place::Var(k));
            !reads
        }
        _ => false,
    }
}

/// The node the statement at `at` comes from.
fn first_node(body: &Block, path: &[usize], at: usize) -> Option<u16> {
    match &block_at(body, path).stmts.get(at)?.kind {
        StmtKind::Assign(a) => a.at.0.node,
        StmtKind::Eval(NodeExpr::Intrinsic(i), OnFalse::Error) => i.at.0.node,
        _ => None,
    }
}

/// Whether a `goto` can enter the block. The decompiler labels blocks only for `break`.
fn has_labels(b: &Block) -> bool {
    b.stmts.iter().any(|s| {
        (s.label.is_some() && !matches!(s.kind, StmtKind::Block(_)))
            || match &s.kind {
                StmtKind::If(_, a, b) => has_labels(a) || b.as_ref().is_some_and(has_labels),
                StmtKind::Loop(b) | StmtKind::While(_, b) | StmtKind::Block(b) => has_labels(b),
                _ => false,
            }
    })
}

fn lets_in(b: &Block, out: &mut Vec<u16>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Let(k, _) | StmtKind::LetPrim(k, _) => out.push(*k),
            StmtKind::If(_, a, b) => {
                lets_in(a, out);
                if let Some(b) = b {
                    lets_in(b, out);
                }
            }
            StmtKind::Loop(b) | StmtKind::While(_, b) | StmtKind::Block(b) => lets_in(b, out),
            _ => {}
        }
    }
}

fn renumber_vars(b: &mut Block, to: &[u16]) {
    b.visit_places(&mut |_, p| {
        if let Place::Var(k) = p {
            *k = to[*k as usize];
        }
    });
    renumber_lets(b, to);
}

fn renumber_lets(b: &mut Block, to: &[u16]) {
    for s in &mut b.stmts {
        match &mut s.kind {
            StmtKind::Let(k, _) | StmtKind::LetPrim(k, _) => *k = to[*k as usize],
            StmtKind::If(_, a, b) => {
                renumber_lets(a, to);
                if let Some(b) = b {
                    renumber_lets(b, to);
                }
            }
            StmtKind::Loop(b) | StmtKind::While(_, b) | StmtKind::Block(b) => renumber_lets(b, to),
            _ => {}
        }
    }
}

/// Renames the variables and loop objects that have a parameter's name, which would read as the
/// parameter.
pub fn avoid_params(f: &mut Function) {
    let params: Vec<String> = f.params.iter().flatten().cloned().collect();
    if params.is_empty() {
        return;
    }
    let mut taken: Vec<String> = f
        .vars
        .iter()
        .map(|v| v.name.clone())
        .chain(params.iter().cloned())
        .collect();
    let mut fresh = |name: &str| {
        let new = (2..)
            .map(|k| format!("{name}_{k}"))
            .find(|n| !taken.contains(n))
            .expect("a free name");
        taken.push(new.clone());
        new
    };
    for v in &mut f.vars {
        if params.contains(&v.name) {
            v.name = fresh(&v.name);
        }
    }
    fn loops(b: &mut Block, params: &[String], fresh: &mut dyn FnMut(&str) -> String) {
        for s in &mut b.stmts {
            if let StmtKind::For(l) = &mut s.kind
                && params.contains(&l.name)
            {
                l.name = fresh(&l.name);
            }
            for inner in s.kind.blocks_mut() {
                loops(inner, params, fresh);
            }
        }
    }
    loops(&mut f.body, &params, &mut fresh);
}
