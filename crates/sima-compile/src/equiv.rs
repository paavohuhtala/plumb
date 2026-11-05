//! Whether a compiled tree does what the original does (`docs/sima-design.md`, "Round trip"):
//! from node 0, both run the same nodes in the same order, edge for edge, over the edges the
//! original can take. Nodes are compared as the game reads them: comparisons up to negation
//! with swapped edges, primitives by the fields their handlers read and the bits `unknown`
//! carries, calls by the arguments the callee can read.

use std::collections::HashSet;

use plumb_resources::bhav::{Bhav, Target};
use simantics_asm::operands::CallArgs;
use simantics_asm::owner::{DataRef, LITERAL};
use simantics_ir::cfg::Exit;
use simantics_ir::semantics::FalseExit;
use simantics_ir::{Node, Op, Tree, effects};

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
    let mut seen = HashSet::new();
    let mut work = vec![(To::Node(0), To::Node(0))];
    while let Some((x, y)) = work.pop() {
        if !seen.insert((x, y)) {
            continue;
        }
        match (x, y) {
            (To::Node(i), To::Node(j)) => {
                let (n, m) = (&a.nodes[i as usize], &b.nodes[j as usize]);
                let args = match n.op {
                    Op::Call { tree, .. } => callee_args(tree),
                    _ => None,
                };
                let swap = same(n, m, args).map_err(|e| format!("node {i}: {e}"))?;
                let (mt, mf) = if swap {
                    (m.on_false, m.on_true)
                } else {
                    (m.on_true, m.on_false)
                };
                let live = effects(n, args).false_exit;
                if live != FalseExit::Always {
                    work.push((to(n.on_true), to(mt)));
                }
                if live != FalseExit::Never {
                    work.push((to(n.on_false), to(mf)));
                }
            }
            (To::Exit(e), To::Exit(f)) if e == f => {}
            (x, y) => return Err(format!("{x:?} where the original goes, {y:?} in the compiled tree")),
        }
    }
    Ok(())
}

/// Whether two nodes do the same, and whether the second's edges are swapped.
fn same(n: &Node, m: &Node, callee_args: Option<u8>) -> Result<bool, String> {
    match (&n.op, &m.op) {
        (Op::Expr(x), Op::Expr(y)) => {
            let (x, sx) = canonical(*x);
            let (y, sy) = canonical(*y);
            if x != y {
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
                    for i in 0..read.min(8) {
                        match (xs[i], ys[i]) {
                            (a, b) if a == b => {}
                            (a, b) => return Err(format!("argument {i}: {a:?} became {b:?}")),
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
                if w != Some(v) && !(v.is_none() && w.is_none()) {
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
