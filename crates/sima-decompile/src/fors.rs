//! `for o in objects(…)` from Set to Next loops (`docs/sima-design.md`, "Decompiler", level 2):
//! `stack.id = 0;` and then `while set_to_next(…) { … }`, whose body never moves the stack
//! object. Inside the body `o` stands for `stack`. Where statements that leave the stack object
//! alone come between the two, the reset stays where it runs and the `for` gets none of its own:
//! the compiler leaves a `for`'s reset out where every write of the stack object reaching it is
//! `stack.id = 0`.

use sima::ast::{Arg, Assign, Block, Cond, DataRef, DefSite, For, Meta, NodeExpr, Place, Stmt, StmtKind};
use simantics_asm::owner::{LITERAL, STACK_ID};
use simantics_ir::cfg::Succ;
use simantics_ir::dataflow::{Flow, Site, reaching, webs};
use simantics_ir::{Effects, Op, Slot, Tree};

/// Rewrites the loops in `b`; returns how many it rewrote.
pub fn introduce(b: &mut Block, tree: &Tree, fx: &[Effects]) -> usize {
    if tree.nodes.is_empty() {
        return 0;
    }
    let flow = Flow::new(tree, fx, |_| None);
    let w = webs(tree, &flow, |s| s == Slot::StackObject);
    let site = |n: u16| {
        let k = *w.at.get(&(n as u32, Slot::StackObject))?;
        Some(match (w.entry[k], w.first[k]) {
            (false, Some(f)) => DefSite::Node(f as u16),
            _ => DefSite::Entry,
        })
    };
    let reach = reaching(tree, &flow);
    let is_reset = |m: usize| match tree.nodes[m].op {
        Op::Expr(e) => e.op == 0x05 && e.lhs == DataRef::new(STACK_ID, 0) && e.rhs == DataRef::new(LITERAL, 0),
        _ => false,
    };
    // Whether the stack object is 0 wherever the loop is entered from outside, past a reset
    // earlier on: the writes reaching the loop's entry edges are all resets.
    let zero_before = |search: u16, body: &Block| {
        let mut inside = Vec::new();
        body.origins(&mut inside);
        let inside: Vec<u16> = inside.iter().filter_map(|o| o.node).chain([search]).collect();
        let into = |e: Option<Succ>| e == Some(Succ::Node(search as u32));
        let mut writes: Vec<Site> = Vec::new();
        if search == 0 {
            writes.push(Site::Entry);
        }
        for (p, node) in flow.nodes.iter().enumerate() {
            if inside.contains(&(p as u16)) || !(into(node.on_true) || into(node.on_false)) {
                continue;
            }
            let always = node.defs.contains(Slot::StackObject);
            let on_true = into(node.on_true) && node.defs_on_true.contains(Slot::StackObject);
            if always || on_true || node.may_defs.contains(Slot::StackObject) {
                writes.push(Site::Node(p as u32));
            }
            if !always {
                writes.extend(reach.of(p, Slot::StackObject).map(|d| d.site));
            }
        }
        !writes.is_empty()
            && writes
                .iter()
                .all(|s| matches!(s, Site::Node(m) if is_reset(*m as usize)))
    };
    // A reset the stack object reaches already 0, which the compiler would leave out.
    let redundant = |m: u16| {
        let mut defs = reach.of(m as usize, Slot::StackObject).peekable();
        defs.peek().is_some() && defs.all(|d| matches!(d.site, Site::Node(k) if k != m as u32 && is_reset(k as usize)))
    };
    let moves = |b: &Block| {
        let mut origins = Vec::new();
        b.origins(&mut origins);
        origins
            .iter()
            .filter_map(|o| o.node)
            .any(|n| fx[n as usize].writes.iter().any(|(s, _)| *s == Slot::StackObject))
    };
    let cx = Cx {
        site: &site,
        moves: &moves,
        zero_before: &zero_before,
        redundant: &redundant,
    };
    rewrite(b, &cx)
}

struct Cx<'a> {
    site: &'a dyn Fn(u16) -> Option<DefSite>,
    moves: &'a dyn Fn(&Block) -> bool,
    zero_before: &'a dyn Fn(u16, &Block) -> bool,
    redundant: &'a dyn Fn(u16) -> bool,
}

fn rewrite(b: &mut Block, cx: &Cx) -> usize {
    let mut count = 0;
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            count += rewrite(inner, cx);
        }
    }
    let mut i = 0;
    while i < b.stmts.len() {
        let kept = matches!(&b.stmts[i].kind, StmtKind::Assign(a) if a.at.0.node.is_some_and(cx.redundant));
        if let Some(next) = b.stmts.get(i + 1)
            && !kept
            && let Some(f) = as_for(&b.stmts[i], next, cx.site, cx.moves)
        {
            b.stmts[i].kind = StmtKind::For(Box::new(f));
            b.stmts.remove(i + 1);
            count += 1;
        } else if let Some(f) = reset_earlier(&b.stmts[i], cx) {
            b.stmts[i].kind = StmtKind::For(Box::new(f));
            count += 1;
        }
        i += 1;
    }
    count
}

/// A Set to Next loop that the stack object enters at 0 from a reset earlier on.
fn reset_earlier(lp: &Stmt, cx: &Cx) -> Option<For> {
    let (search, body) = search_loop(lp, cx.moves)?;
    let node = search.origin().node?;
    if !(cx.zero_before)(node, body) {
        return None;
    }
    Some(For {
        name: "o".to_owned(),
        init: Assign {
            lhs: Place::Ref(DataRef::new(STACK_ID, 0)),
            op: 0x05,
            rhs: Place::Ref(DataRef::new(LITERAL, 0)),
            at: Meta::default(),
        },
        search: search.clone(),
        body: body.clone(),
        web: Meta((cx.site)(node)),
    })
}

/// `while set_to_next(…) { … }` without `into:`, whose body never moves the stack object.
fn search_loop<'a>(lp: &'a Stmt, moves: &dyn Fn(&Block) -> bool) -> Option<(&'a NodeExpr, &'a Block)> {
    let StmtKind::While(Cond::Node(search @ NodeExpr::Intrinsic(i)), body) = &lp.kind else {
        return None;
    };
    let into = i.args.iter().any(|a| matches!(a, Arg::Named(n, _) if n == "into"));
    (lp.label.is_none() && i.name == "set_to_next" && !into && !moves(body)).then_some((search, body))
}

fn as_for(
    init: &Stmt,
    lp: &Stmt,
    site: &dyn Fn(u16) -> Option<DefSite>,
    moves: &dyn Fn(&Block) -> bool,
) -> Option<For> {
    let StmtKind::Assign(a) = init.kind else { return None };
    let zero =
        a.op == 0x05 && a.lhs == Place::Ref(DataRef::new(STACK_ID, 0)) && a.rhs == Place::Ref(DataRef::new(LITERAL, 0));
    if !zero || init.label.is_some() {
        return None;
    }
    let (search, body) = search_loop(lp, moves)?;
    Some(For {
        name: "o".to_owned(),
        init: a,
        search: search.clone(),
        body: body.clone(),
        web: Meta(a.at.0.node.and_then(site)),
    })
}
