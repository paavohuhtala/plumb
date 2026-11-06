//! `for o in objects(…)` from Set to Next loops (`docs/sima-design.md`, "Decompiler", level 2):
//! `stack.id = 0;` and then `while set_to_next(…) { … }`, whose body never moves the stack
//! object. Inside the body `o` stands for `stack`.

use sima::ast::{Arg, Block, Cond, DataRef, DefSite, For, Meta, NodeExpr, Place, Stmt, StmtKind};
use simantics_asm::owner::{LITERAL, STACK_ID};
use simantics_ir::dataflow::{Flow, webs};
use simantics_ir::{Effects, Slot, Tree};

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
    let moves = |b: &Block| {
        let mut origins = Vec::new();
        b.origins(&mut origins);
        origins
            .iter()
            .filter_map(|o| o.node)
            .any(|n| fx[n as usize].writes.iter().any(|(s, _)| *s == Slot::StackObject))
    };
    rewrite(b, &site, &moves)
}

fn rewrite(b: &mut Block, site: &dyn Fn(u16) -> Option<DefSite>, moves: &dyn Fn(&Block) -> bool) -> usize {
    let mut count = 0;
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            count += rewrite(inner, site, moves);
        }
    }
    let mut i = 0;
    while i + 1 < b.stmts.len() {
        if let Some(f) = as_for(&b.stmts[i], &b.stmts[i + 1], site, moves) {
            b.stmts[i].kind = StmtKind::For(Box::new(f));
            b.stmts.remove(i + 1);
            count += 1;
        }
        i += 1;
    }
    count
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
    if !zero || init.label.is_some() || lp.label.is_some() {
        return None;
    }
    let StmtKind::While(Cond::Node(search @ NodeExpr::Intrinsic(i)), body) = &lp.kind else {
        return None;
    };
    let into = i.args.iter().any(|a| matches!(a, Arg::Named(n, _) if n == "into"));
    if i.name != "set_to_next" || into || moves(body) {
        return None;
    }
    Some(For {
        name: "o".to_owned(),
        init: a,
        search: search.clone(),
        body: body.clone(),
        web: Meta(a.at.0.node.and_then(site)),
    })
}
