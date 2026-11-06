//! Rewrites that keep the nodes and their order: early exits instead of `else`, guard clauses,
//! `while` loops, and `return c` for a branch to the two exits.

use sima::ast::{Block, Cond, Stmt, StmtKind};

pub fn block(stmts: Vec<Stmt>) -> Vec<Stmt> {
    let mut out: Vec<Stmt> = Vec::new();
    for s in stmts {
        for s in stmt(s) {
            push(&mut out, s);
        }
    }
    out
}

/// Appends `s`, joining `if c { return x; }` and a following `return y;` when `x` is a
/// constant.
fn push(out: &mut Vec<Stmt>, s: Stmt) {
    if let (
        StmtKind::Return(y),
        Some(Stmt {
            kind: StmtKind::If(c, then, None),
            ..
        }),
    ) = (&s.kind, out.last())
        && s.label.is_none()
        && then.tail.is_none()
        && let [
            Stmt {
                label: None,
                kind: StmtKind::Return(x),
                ..
            },
        ] = &then.stmts[..]
    {
        // `if c { return true; } return y;` is `return c || y;`; with `return false` it is
        // `return !c && y;`.
        let joined = match (x, y) {
            (Cond::True, Cond::False) => Some(c.clone()),
            (Cond::False, Cond::True) => Some(c.clone().negate()),
            (Cond::True, Cond::True) | (Cond::False, Cond::False) => None,
            (Cond::True, y) => Some(Cond::or(vec![c.clone(), y.clone()])),
            (Cond::False, y) => Some(Cond::and(vec![c.clone().negate(), y.clone()])),
            _ => None,
        };
        if let Some(joined) = joined {
            out.last_mut().unwrap().kind = StmtKind::Return(joined);
            return;
        }
    }
    out.push(s);
}

/// One statement, simplified; an `if` or a loop may become several.
fn stmt(s: Stmt) -> Vec<Stmt> {
    let Stmt { label, kind, .. } = s;
    match kind {
        StmtKind::If(c, then, otherwise) => {
            let then = Block::new(block(then.stmts));
            let otherwise = otherwise.map(|b| Block::new(block(b.stmts))).filter(|b| !b.is_empty());
            let Some(otherwise) = otherwise else {
                return guard(label, c, then);
            };
            if then.is_empty() {
                return guard(label, c.negate(), otherwise);
            }
            // The branch that leaves goes inside, the other one follows unnested.
            let (c, inner, rest) = match (diverges(&then), diverges(&otherwise)) {
                (true, false) => (c, then, otherwise),
                (false, true) => (c.negate(), otherwise, then),
                (true, true) if size(&otherwise) < size(&then) => (c.negate(), otherwise, then),
                (true, true) => (c, then, otherwise),
                (false, false) => {
                    return vec![Stmt {
                        comments: Default::default(),
                        label,
                        kind: StmtKind::If(c, then, Some(otherwise)),
                    }];
                }
            };
            let mut out = guard(label, c, inner);
            out.extend(rest.stmts);
            out
        }
        StmtKind::Loop(body) => looped(label, block(body.stmts)),
        StmtKind::While(c, body) => vec![Stmt {
            comments: Default::default(),
            label,
            kind: StmtKind::While(c, Block::new(block(body.stmts))),
        }],
        StmtKind::Block(body) => vec![Stmt {
            comments: Default::default(),
            label,
            kind: StmtKind::Block(Block::new(block(body.stmts))),
        }],
        kind => vec![Stmt {
            comments: Default::default(),
            label,
            kind,
        }],
    }
}

/// `if c { then }`. A guard clause whose condition is an `||` with an `&&` inside becomes one
/// `if` per alternative: `if a && b || c { continue; }` is `if a && b { continue; }` and
/// `if c { continue; }`.
fn guard(label: Option<String>, c: Cond, then: Block) -> Vec<Stmt> {
    let jump = match (&then.stmts[..], &then.tail) {
        ([s], None) if s.label.is_none() && is_jump(s) => Some(s.clone()),
        _ => None,
    };
    match (c, jump) {
        (Cond::Or(items), Some(jump)) if items.iter().any(|c| matches!(c, Cond::And(_))) => {
            let mut label = label;
            items
                .into_iter()
                .map(|c| Stmt {
                    comments: Default::default(),
                    label: label.take(),
                    kind: StmtKind::If(c, Block::new(vec![jump.clone()]), None),
                })
                .collect()
        }
        (c, _) => vec![Stmt {
            comments: Default::default(),
            label,
            kind: StmtKind::If(c, then, None),
        }],
    }
}

fn is_jump(s: &Stmt) -> bool {
    matches!(
        s.kind,
        StmtKind::Break(_)
            | StmtKind::Continue(_)
            | StmtKind::Goto(_)
            | StmtKind::Error
            | StmtKind::FallOffEnd
            | StmtKind::Return(Cond::True | Cond::False)
    )
}

/// A `loop` with a simplified body, as a `while` where its first statement decides whether it
/// goes on.
fn looped(label: Option<String>, body: Vec<Stmt>) -> Vec<Stmt> {
    let mut body = trailing_guards(body);
    let own = label.as_deref();
    if let Some(Stmt {
        label: None,
        kind: StmtKind::If(c, then, None),
        ..
    }) = body.first()
        && then.tail.is_none()
    {
        // `loop { if c { break; } … }` is `while !c { … }`.
        if let [
            Stmt {
                label: None,
                kind: StmtKind::Break(l),
                ..
            },
        ] = &then.stmts[..]
            && (l.is_none() || l.as_deref() == own)
        {
            let c = c.clone().negate();
            body.remove(0);
            return vec![Stmt {
                comments: Default::default(),
                label,
                kind: StmtKind::While(c, Block::new(body)),
            }];
        }
        // `loop { if c { A } … }`, where A leaves without naming the loop and nothing else
        // breaks out of it, is `while !c { … } A`.
        if diverges(then) && !jumps(&then.stmts, own, true, true) && !jumps(&body[1..], own, true, false) {
            let Some(StmtKind::If(c, then, None)) = Some(body.remove(0).kind) else {
                unreachable!()
            };
            let mut out = vec![Stmt {
                comments: Default::default(),
                label,
                kind: StmtKind::While(c.negate(), Block::new(body)),
            }];
            out.extend(then.stmts);
            return out;
        }
    }
    vec![Stmt {
        comments: Default::default(),
        label,
        kind: StmtKind::Loop(Block::new(body)),
    }]
}

/// A loop body's trailing `if c { … }` as `if !c { continue; } …`, repeatedly.
fn trailing_guards(mut body: Vec<Stmt>) -> Vec<Stmt> {
    while let Some(Stmt {
        label: None,
        kind: StmtKind::If(_, then, None),
        ..
    }) = body.last()
        && then.tail.is_none()
        && size(then) >= 2
    {
        let Some(StmtKind::If(c, then, None)) = body.pop().map(|s| s.kind) else {
            unreachable!()
        };
        for s in guard(None, c.negate(), Block::new(vec![Stmt::new(StmtKind::Continue(None))])) {
            body.push(s);
        }
        for s in then.stmts {
            push(&mut body, s);
        }
    }
    body
}

/// Whether control never goes past the end of the block.
fn diverges(b: &Block) -> bool {
    b.tail.is_some() || b.stmts.last().is_some_and(stmt_diverges)
}

fn stmt_diverges(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Break(_)
        | StmtKind::Continue(_)
        | StmtKind::Goto(_)
        | StmtKind::Return(_)
        | StmtKind::Error
        | StmtKind::FallOffEnd => true,
        StmtKind::If(_, a, Some(b)) => diverges(a) && diverges(b),
        StmtKind::Loop(b) => !jumps(&b.stmts, s.label.as_deref(), true, false),
        StmtKind::Block(b) => diverges(b) && !jumps(&b.stmts, s.label.as_deref(), false, false),
        _ => false,
    }
}

/// Whether a `break` in `stmts` (or a `continue`, with `continues`) names the loop labelled
/// `label`; `inner` while no other loop is in between.
fn jumps(stmts: &[Stmt], label: Option<&str>, inner: bool, continues: bool) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Break(None) => inner,
        StmtKind::Break(Some(l)) => Some(l.as_str()) == label,
        StmtKind::Continue(None) => continues && inner,
        StmtKind::Continue(Some(l)) => continues && Some(l.as_str()) == label,
        StmtKind::If(_, a, b) => {
            jumps(&a.stmts, label, inner, continues)
                || b.as_ref().is_some_and(|b| jumps(&b.stmts, label, inner, continues))
        }
        StmtKind::Loop(b) | StmtKind::While(_, b) => jumps(&b.stmts, label, false, continues),
        StmtKind::Block(b) => jumps(&b.stmts, label, inner, continues),
        _ => false,
    })
}

fn size(b: &Block) -> usize {
    b.stmts
        .iter()
        .map(|s| match &s.kind {
            StmtKind::If(_, a, b) => 1 + size(a) + b.as_ref().map_or(0, size),
            StmtKind::Loop(b) | StmtKind::While(_, b) | StmtKind::Block(b) => 1 + size(b),
            _ => 1,
        })
        .sum()
}

/// A function body: a final `return c;` becomes the tail condition.
pub fn body(stmts: Vec<Stmt>) -> Block {
    let mut stmts = block(stmts);
    let tail = match stmts.last() {
        Some(Stmt {
            label: None,
            kind: StmtKind::Return(_),
            ..
        }) => match stmts.pop().map(|s| s.kind) {
            Some(StmtKind::Return(c)) => Some(c),
            _ => unreachable!(),
        },
        _ => None,
    };
    Block {
        comments: Default::default(),
        stmts,
        tail,
    }
}
