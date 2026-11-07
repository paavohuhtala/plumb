//! A check of the structurer: the decompiled function, lowered by the rules of
//! `docs/sima-reference.md` ("Lowering"), must run the same nodes in the same order as the tree,
//! edge for edge. Nodes are compared by their Sima forms, so this checks control flow, not
//! operands; the compiler's round trip checks those.

use std::collections::HashSet;

use sima::ast::{Assign, CmpOp, Function, LetCall, NodeExpr};
use sima::lower::{Emit, Exit, V};

use crate::graph::To;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    Assign(Assign),
    Expr(NodeExpr),
}

/// Lowers to Sima forms; a `let` call's results come from the temps its binds name.
struct Forms;

impl Emit for Forms {
    type Node = Form;

    fn node(&mut self, e: &NodeExpr) -> Result<Form, String> {
        Ok(Form::Expr(e.clone()))
    }

    fn assign(&mut self, a: &Assign) -> Form {
        Form::Assign(*a)
    }

    fn results(&self, l: &LetCall) -> Result<Vec<u16>, String> {
        Ok(l.binds.iter().map(|b| b.temp.0).collect())
    }
}

fn exit(e: Exit) -> To {
    match e {
        Exit::True => To::True,
        Exit::False => To::False,
        Exit::Error => To::Error,
        Exit::FallOff => To::FallOff,
    }
}

/// One node of the tree: its form and the edges it can take (`None` where it never does).
pub struct Node {
    pub form: Form,
    pub on_true: Option<To>,
    pub on_false: Option<To>,
}

/// A comparison as one of `>`, `<` and `==`, and whether the edges swap to get there.
fn canonical(form: &Form) -> (Form, bool) {
    if let Form::Expr(NodeExpr::Compare(c)) = form
        && matches!(c.op, CmpOp::Le | CmpOp::Ge | CmpOp::Ne)
    {
        return (Form::Expr(NodeExpr::Compare(c.negated())), true);
    }
    (form.clone(), false)
}

/// Checks `f` against the tree's nodes, entered at node 0. The error says where they differ.
pub fn check(f: &Function, nodes: &[Node]) -> Result<(), String> {
    let lw = sima::lower::lower(f, &mut Forms)?;
    if let Some((l, _)) = lw.labels.iter().find(|&(_, &at)| matches!(lw.v[at], V::Nop(None))) {
        return Err(format!("goto '{l} names no statement"));
    }
    if nodes.is_empty() {
        return Ok(());
    }
    let mut seen = HashSet::new();
    let mut work = vec![(To::V(0), lw.entry)];
    while let Some((o, l)) = work.pop() {
        if !seen.insert((o, l)) {
            continue;
        }
        let at = lw.resolve(l).map_err(|e| format!("{o:?}: {e}"))?;
        match (o, &lw.v[at]) {
            (To::V(n), V::Node { node: form, t, f }) => {
                let node = &nodes[n as usize];
                let (want, swap_o) = canonical(&node.form);
                let (got, swap_l) = canonical(form);
                if want != got {
                    return Err(format!("node {n}: expected {:?}, the Sima runs {:?}", node.form, form));
                }
                let (t, f) = if swap_o != swap_l { (*f, *t) } else { (*t, *f) };
                if let Some(to) = node.on_true {
                    work.push((to, t));
                }
                if let Some(to) = node.on_false {
                    work.push((to, f));
                }
            }
            (To::V(n), other) => return Err(format!("node {n}: the Sima goes to {other:?}")),
            (o, V::Exit(e)) if o == exit(*e) => {}
            (o, other) => return Err(format!("{o:?}: the Sima goes to {other:?}")),
        }
    }
    Ok(())
}
