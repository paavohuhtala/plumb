//! `x += 1;` and then `x < y` for `x.inc_lt(y)`, and `x -= 1;` and `x > y` for `x.dec_gt(y)`
//! (`docs/sima-design.md`, "Decompiler", level 2), where the fused node is a condition's first
//! test and the two do the same ([`simantics_ir::semantics::split_step`]). A `while` that tests
//! it becomes a `loop` that steps first. The compiler fuses the pair again.

use sima::ast::{Assign, Block, CmpOp, Compare, Cond, DataRef, Function, NodeExpr, Place, Stmt, StmtKind};
use simantics_asm::operands::Expr;
use simantics_asm::owner::LITERAL;
use simantics_ir::semantics::split_step;

/// Splits the steps in `f`; returns how many it split.
pub fn introduce(f: &mut Function) -> usize {
    rewrite(&mut f.body)
}

fn rewrite(b: &mut Block) -> usize {
    let mut count = 0;
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            count += rewrite(inner);
        }
    }
    let mut out = Vec::with_capacity(b.stmts.len());
    for mut s in std::mem::take(&mut b.stmts) {
        match &mut s.kind {
            StmtKind::If(c, ..) | StmtKind::Assert(c) | StmtKind::Return(c) => {
                if let Some(step) = split(c) {
                    out.push(Stmt {
                        comments: Default::default(),
                        label: s.label.take(),
                        kind: StmtKind::Assign(step),
                    });
                    count += 1;
                }
            }
            StmtKind::While(c, body) => {
                let mut c = c.clone();
                if let Some(step) = split(&mut c) {
                    // `loop { x += 1; if !c { break; } … }`: `continue` steps again.
                    let body = std::mem::take(body);
                    let mut stmts = vec![
                        Stmt::new(StmtKind::Assign(step)),
                        Stmt::new(StmtKind::If(
                            c.negate(),
                            Block::new(vec![Stmt::new(StmtKind::Break(None))]),
                            None,
                        )),
                    ];
                    stmts.extend(body.stmts);
                    s.kind = StmtKind::Loop(Block {
                        comments: Default::default(),
                        stmts,
                        tail: body.tail,
                    });
                    count += 1;
                }
            }
            _ => {}
        }
        out.push(s);
    }
    b.stmts = out;
    if let Some(c) = &mut b.tail
        && let Some(step) = split(c)
    {
        b.stmts.push(Stmt::new(StmtKind::Assign(step)));
        count += 1;
    }
    count
}

/// Splits the first test of `c` if it is a step that can be split: the step, with the test
/// left as the comparison.
fn split(c: &mut Cond) -> Option<Assign> {
    match c {
        Cond::And(v) | Cond::Or(v) => split(&mut v[0]),
        Cond::Not(inner) => {
            let step = split(inner)?;
            // Canonical form: `!(a < b)` is `a >= b`.
            if let Cond::Node(NodeExpr::Compare(x)) = **inner {
                *c = Cond::Node(NodeExpr::Compare(x.negated()));
            }
            Some(step)
        }
        Cond::Node(NodeExpr::Method(a)) => {
            let (Place::Ref(lhs), Place::Ref(rhs)) = (a.lhs, a.rhs) else {
                return None;
            };
            let (step, cmp) = split_step(Expr { lhs, op: a.op, rhs })?;
            let a = *a;
            *c = Cond::Node(NodeExpr::Compare(Compare {
                lhs: a.lhs,
                op: CmpOp::from_code(cmp.op)?,
                rhs: a.rhs,
                at: a.at,
            }));
            Some(Assign {
                lhs: a.lhs,
                op: step.op,
                rhs: Place::Ref(DataRef::new(LITERAL, 1)),
                at: a.at,
            })
        }
        _ => None,
    }
}
