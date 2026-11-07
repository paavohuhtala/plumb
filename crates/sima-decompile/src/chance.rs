//! `chance(p%)` (`docs/sima-design.md`, "Decompiler", level 2): `temp[0] = random(below: 100);`
//! right before a condition whose first test is `temp[0] < p` is that test as `chance(p%)`, and
//! `temp[0] >= p` is `!chance(p%)`, where nothing in the tree reads the roll after the test.

use sima::ast::{Block, Chance, CmpOp, Cond, Function, Meta, NodeExpr, OnFalse, Origin, Stmt, StmtKind};
use simantics_ir::dataflow::{Flow, SlotSet, liveness};
use simantics_ir::semantics::Push;
use simantics_ir::{Effects, Slot, Tree};

use crate::Program;

/// Rewrites the rolls in `f`; returns how many it rewrote.
pub fn introduce(f: &mut Function, tree: &Tree, fx: &[Effects], env: &dyn Program) -> usize {
    if tree.nodes.is_empty() {
        return 0;
    }
    let flow = Flow::new(tree, fx, |i| match fx[i].push {
        Push::Tree(id) => env.callee_summary(id),
        _ => None,
    });
    // A roll that reaches an exit shows in the function's effects ("writes temp 0"), not in its
    // body.
    let live = liveness(&flow, SlotSet::EMPTY);
    let dead = |n: u16| !live.live_out(&flow, n as usize).contains(Slot::Temp(0));
    rewrite(&mut f.body, &dead)
}

fn rewrite(b: &mut Block, dead: &dyn Fn(u16) -> bool) -> usize {
    let mut count = 0;
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            count += rewrite(inner, dead);
        }
    }
    let mut i = 0;
    while i + 1 < b.stmts.len() {
        if let Some(random) = roll(&b.stmts[i])
            && b.stmts[i + 1].label.is_none()
            && let StmtKind::If(c, ..) | StmtKind::Assert(c) | StmtKind::Return(c) = &mut b.stmts[i + 1].kind
            && test(c, random, dead)
        {
            let label = b.stmts.remove(i).label;
            b.stmts[i].label = label;
            count += 1;
        }
        i += 1;
    }
    // The block's tail condition.
    if let Some(last) = b.stmts.last()
        && last.label.is_none()
        && let Some(random) = roll(last)
        && let Some(c) = &mut b.tail
        && test(c, random, dead)
    {
        b.stmts.pop();
        count += 1;
    }
    count
}

/// The origin of `temp[0] = random(below: 100);`.
fn roll(s: &Stmt) -> Option<Meta<Origin>> {
    let StmtKind::Eval(NodeExpr::Intrinsic(r), OnFalse::Error) = &s.kind else {
        return None;
    };
    (Chance::new(Chance::ROLL, r.at, Meta::default()).random == *r).then_some(r.at)
}

/// Turns the first test of `c` into `chance`, if it tests the roll and the roll is dead after.
fn test(c: &mut Cond, random: Meta<Origin>, dead: &dyn Fn(u16) -> bool) -> bool {
    let cmp = match c {
        Cond::And(v) | Cond::Or(v) => return test(&mut v[0], random, dead),
        Cond::Node(NodeExpr::Compare(x)) => *x,
        Cond::Not(inner) => match &mut **inner {
            Cond::Node(NodeExpr::Compare(x)) => x.negated(),
            inner => return test(inner, random, dead),
        },
        _ => return false,
    };
    if cmp.lhs != Chance::ROLL || cmp.rhs == Chance::ROLL || !cmp.at.0.node.is_some_and(dead) {
        return false;
    }
    let chance = Cond::Chance(Box::new(Chance::new(cmp.rhs, random, cmp.at)));
    *c = match cmp.op {
        CmpOp::Lt => chance,
        CmpOp::Ge => Cond::Not(Box::new(chance)),
        _ => return false,
    };
    true
}
