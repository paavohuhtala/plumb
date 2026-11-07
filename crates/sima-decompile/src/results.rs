//! Results in temps (`docs/sima-design.md`, "Decompiler", level 2): a function whose callers read
//! temps it writes on every path that returns true returns them, `-> (i16, i16)`, or
//! `-> Option<…>` where it can also return false, which is `None`. At each `return true`, the
//! writes of result temps right before it, in the results' order, become its values:
//! `temp[0] = x; temp[1] = y; return true;` is `return Some((x, y));`. A result nothing writes
//! there is the temp itself, which the compiler writes no node for.

use sima::ast::{Assign, Block, Cond, DataRef, ExprOp, Function, OnFalse, Place, Results, StmtKind};
use simantics_asm::owner::TEMP;
use simantics_ir::Slot;
use simantics_ir::semantics::ref_reads;

/// Gives `f` the results `temps` (a mask) where every exit is a plain `true` or `false`;
/// returns whether it did.
pub fn introduce(f: &mut Function, temps: u8) -> bool {
    let temps: Vec<u16> = (0..8).filter(|k| temps & (1 << k) != 0).collect();
    if temps.is_empty() || !plain_exits(&f.body) {
        return false;
    }
    let option = can_false(&f.body);
    fold(&mut f.body, &temps);
    let types = vec![None; temps.len()];
    f.results = Some(Results { temps, option, types });
    true
}

/// Whether every exit returns `true` or `false`, not a condition.
fn plain_exits(b: &Block) -> bool {
    let plain = |c: &Cond| matches!(c, Cond::True | Cond::False);
    b.tail.as_ref().is_none_or(plain)
        && b.stmts.iter().all(|s| match &s.kind {
            StmtKind::Return(c) => plain(c),
            k => k.blocks().into_iter().all(plain_exits),
        })
}

fn can_false(b: &Block) -> bool {
    b.tail == Some(Cond::False)
        || b.stmts.iter().any(|s| match &s.kind {
            StmtKind::Return(Cond::False) | StmtKind::Eval(_, OnFalse::Return) => true,
            k => k.blocks().into_iter().any(can_false),
        })
}

/// Turns each `true` exit in `b` into the results, taking in the writes of them before it.
fn fold(b: &mut Block, temps: &[u16]) {
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            fold(inner, temps);
        }
    }
    let mut i = 0;
    while i < b.stmts.len() {
        if matches!(b.stmts[i].kind, StmtKind::Return(Cond::True)) {
            let labelled = b.stmts[i].label.is_some();
            let (from, values) = values(b, i, temps, labelled);
            b.stmts[i].kind = StmtKind::Return(values);
            b.stmts.drain(from..i);
            i = from;
        }
        i += 1;
    }
    if b.tail == Some(Cond::True) {
        let end = b.stmts.len();
        let (from, values) = values(b, end, temps, false);
        b.stmts.truncate(from);
        b.tail = Some(values);
    }
}

/// The values of the exit before statement `at`: the writes of result temps that end there,
/// in the results' order, and where they start.
fn values(b: &Block, at: usize, temps: &[u16], labelled: bool) -> (usize, Cond) {
    let mut from = at;
    // Result temps taken so far, from the last.
    let mut next = temps.len();
    let mut taken: Vec<Option<Assign>> = vec![None; temps.len()];
    while !labelled && from > 0 {
        let s = &b.stmts[from - 1];
        let StmtKind::Assign(a) = s.kind else { break };
        let Place::Ref(lhs) = a.lhs else { break };
        let Some(k) = temps[..next].iter().position(|&t| lhs == DataRef::new(TEMP, t)) else {
            break;
        };
        let reads_temps = match a.rhs {
            Place::Ref(r) => ref_reads(r).iter().any(|s| matches!(s, Slot::Temp(_) | Slot::AnyTemp)),
            Place::Var(_) => false,
        };
        if a.op != ExprOp::Assign || reads_temps || s.label.is_some() {
            break;
        }
        taken[k] = Some(a);
        next = k;
        from -= 1;
    }
    let values = temps
        .iter()
        .zip(taken)
        .map(|(&t, a)| {
            a.unwrap_or_else(|| {
                let temp = Place::Ref(DataRef::new(TEMP, t));
                Assign {
                    lhs: temp,
                    op: ExprOp::Assign,
                    rhs: temp,
                    at: Default::default(),
                }
            })
        })
        .collect();
    (from, Cond::Values(values))
}
