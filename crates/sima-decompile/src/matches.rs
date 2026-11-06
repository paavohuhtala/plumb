//! `match` from chains of `==` tests of one value (`docs/sima-design.md`, "Decompiler",
//! level 2): `if x == a { A } else if x == b || x == c { B } else { C }`, and runs of guards
//! `if x == a { A }` whose blocks leave, which may end in the inverted guard
//! `if x != b && x != c { L }` before a short rest of the block. Patterns are literals and
//! constants; the `match` lowers to the same nodes in the same order.

use sima::ast::{Arm, Block, CmpOp, Compare, Cond, NodeExpr, Place, Stmt, StmtKind};
use simantics_asm::owner::{CONST, CONST_TEMP, LITERAL};

/// The most statements of a block an inverted last guard takes into its arm.
const REST: usize = 4;

/// Rewrites the chains in `b` and the blocks within it; returns how many it rewrote.
pub fn introduce(b: &mut Block) -> usize {
    let mut count = 0;
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            count += introduce(inner);
        }
    }
    let mut i = 0;
    while i < b.stmts.len() {
        if let Some(m) = else_chain(&b.stmts[i]) {
            b.stmts[i].kind = m;
            count += 1;
        } else if let Some((StmtKind::Match(x, mut arms, _), n)) = guards(&b.stmts[i..]) {
            // An inverted guard after them takes the rest of the block as its arm.
            let rest = b.stmts.len().saturating_sub(i + n + 1) + usize::from(b.tail.is_some());
            match b.stmts.get(i + n).and_then(inverted) {
                Some((y, pats, leave)) if y == x && rest <= REST => {
                    let after: Vec<Stmt> = b.stmts.drain(i + n + 1..).collect();
                    let body = Block {
                        comments: Default::default(),
                        stmts: after,
                        tail: b.tail.take(),
                    };
                    arms.push(Arm { pats, body });
                    b.stmts[i].kind = StmtKind::Match(x, arms, Some(leave));
                    b.stmts.truncate(i + 1);
                }
                _ if n >= 2 => {
                    b.stmts[i].kind = StmtKind::Match(x, arms, None);
                    b.stmts.drain(i + 1..i + n);
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
            count += 1;
        }
        i += 1;
    }
    count
}

/// The scrutinee and comparisons of a condition that tests one value against patterns.
fn arm(c: &Cond) -> Option<(Place, Vec<Compare>)> {
    let items: Vec<&Cond> = match c {
        Cond::Or(v) => v.iter().collect(),
        c => vec![c],
    };
    let mut pats = Vec::new();
    for c in items {
        let Cond::Node(NodeExpr::Compare(p)) = c else {
            return None;
        };
        let constant = matches!(p.rhs, Place::Ref(r) if matches!(r.owner, LITERAL | CONST | CONST_TEMP));
        if p.op != CmpOp::Eq || !constant || pats.first().is_some_and(|f: &Compare| f.lhs != p.lhs) {
            return None;
        }
        pats.push(*p);
    }
    Some((pats[0].lhs, pats))
}

/// `if x == a { … } else if x == b { … } else { … }` with two or more tests.
fn else_chain(s: &Stmt) -> Option<StmtKind> {
    let StmtKind::If(c, then, Some(_)) = &s.kind else {
        return None;
    };
    let (x, pats) = arm(c)?;
    let mut arms = vec![Arm {
        pats,
        body: then.clone(),
    }];
    let mut rest = match &s.kind {
        StmtKind::If(_, _, rest) => rest.as_ref(),
        _ => None,
    };
    let mut other = None;
    while let Some(b) = rest {
        match (&b.stmts[..], &b.tail) {
            (
                [
                    Stmt {
                        label: None,
                        kind: StmtKind::If(c, then, next),
                        ..
                    },
                ],
                None,
            ) if arm(c).is_some_and(|(y, _)| y == x) => {
                arms.push(Arm {
                    pats: arm(c)?.1,
                    body: then.clone(),
                });
                rest = next.as_ref();
            }
            _ => {
                other = Some(b.clone());
                rest = None;
            }
        }
    }
    (arms.len() >= 2).then_some(StmtKind::Match(x, arms, other))
}

/// Guards in a row testing one value, each block leaving: the `match` they start, and how many
/// statements they are.
fn guards(stmts: &[Stmt]) -> Option<(StmtKind, usize)> {
    let mut arms = Vec::new();
    let mut x = None;
    for s in stmts {
        let StmtKind::If(c, then, None) = &s.kind else { break };
        let Some((y, pats)) = arm(c) else { break };
        if s.label.is_some() && !arms.is_empty() || x.is_some_and(|x| x != y) || !leaves(then) {
            break;
        }
        x = Some(y);
        arms.push(Arm {
            pats,
            body: then.clone(),
        });
    }
    let n = arms.len();
    let x = x?;
    (n >= 1 && stmts[0].label.is_none()).then_some((StmtKind::Match(x, arms, None), n))
}

/// `if x != a && x != b { L }` with `L` leaving: the scrutinee, the patterns as `==` tests,
/// and `L`.
fn inverted(s: &Stmt) -> Option<(Place, Vec<Compare>, Block)> {
    let StmtKind::If(c, then, None) = &s.kind else {
        return None;
    };
    if s.label.is_some() || !leaves(then) {
        return None;
    }
    let items: Vec<&Cond> = match c {
        Cond::And(v) => v.iter().collect(),
        c => vec![c],
    };
    let mut pats: Vec<Compare> = Vec::new();
    for c in items {
        let Cond::Node(NodeExpr::Compare(p)) = c else {
            return None;
        };
        if p.op != CmpOp::Ne || pats.first().is_some_and(|f| f.lhs != p.lhs) {
            return None;
        }
        pats.push(p.negated());
    }
    let (x, pats) = arm(&Cond::or(
        pats.into_iter().map(|p| Cond::Node(NodeExpr::Compare(p))).collect(),
    ))?;
    Some((x, pats, then.clone()))
}

/// Whether a block never runs past its end.
fn leaves(b: &Block) -> bool {
    b.tail.is_some()
        || b.stmts.last().is_some_and(|s| {
            matches!(
                s.kind,
                StmtKind::Return(_)
                    | StmtKind::Break(_)
                    | StmtKind::Continue(_)
                    | StmtKind::Goto(_)
                    | StmtKind::Error
                    | StmtKind::FallOffEnd
            )
        })
}
