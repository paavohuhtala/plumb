//! Copy propagation (`docs/sima-design.md`, "Decompiler", level 2): a local that only holds a
//! copy of the stack object or a parameter, read where that still holds the same value
//! ([`simantics_ir::dataflow::copies`]), is read as the original instead, and the copy is left
//! out. `local[1] = stack.id; … local[3] = local[1];` is `local[3] = stack.id;`, which a `for`
//! prints as `o.id`.

use sima::ast::{Block, DataRef, ExprOp, Function, Place, StmtKind};
use simantics_asm::owner::{LOCAL, PARAM, STACK_ID};
use simantics_ir::dataflow::{Flow, copies};
use simantics_ir::{Effects, Op, Tree};

/// Propagates the copies in `f`; returns the copy nodes left out.
pub fn propagate(f: &mut Function, tree: &Tree, fx: &[Effects]) -> Vec<u16> {
    if tree.nodes.is_empty() {
        return Vec::new();
    }
    let flow = Flow::new(tree, fx, |_| None);
    let mut out = Vec::new();
    for c in copies(tree, &flow) {
        // Node 0 stays: the next node may be anchored elsewhere.
        let local = DataRef::new(LOCAL, c.local);
        // A use that also writes the local keeps it: only its right side would change.
        let writes = c
            .uses
            .iter()
            .any(|&u| matches!(tree.nodes[u as usize].op, Op::Expr(e) if e.lhs == local && e.op == ExprOp::Assign));
        if !matches!(c.from.owner, STACK_ID | PARAM)
            || c.nodes.contains(&0)
            || writes
            || c.nodes.iter().any(|&n| labelled(&f.body, n as u16))
        {
            continue;
        }
        let local = Place::Ref(local);
        f.body.visit_places(&mut |o, p| {
            if *p == local && o.node.is_some_and(|n| c.uses.contains(&u32::from(n))) {
                *p = Place::Ref(c.from);
            }
        });
        for &n in &c.nodes {
            drop_node(&mut f.body, n as u16);
            out.push(n as u16);
        }
    }
    out.sort_unstable();
    out
}

/// Whether a labelled statement assigns at node `n`.
fn labelled(b: &Block, n: u16) -> bool {
    b.stmts.iter().any(|s| {
        (s.label.is_some() && matches!(&s.kind, StmtKind::Assign(a) if a.at.0.node == Some(n)))
            || s.kind.blocks().into_iter().any(|b| labelled(b, n))
    })
}

/// Leaves out every copy of the assignment at node `n`.
fn drop_node(b: &mut Block, n: u16) {
    b.stmts
        .retain(|s| !matches!(&s.kind, StmtKind::Assign(a) if a.at.0.node == Some(n)));
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            drop_node(inner, n);
        }
    }
}
