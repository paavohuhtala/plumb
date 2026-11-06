//! Results at the call (`docs/sima-design.md`, "Decompiler", level 2): a call of a function with
//! results whose true exit goes straight on to `let`s copying its result temps, in the results'
//! order, binds them: `f(…); let x = temp[0];` is `let x = f(…);`, `f(…)?;` before them is
//! `let x = f(…)?;`, and `if !f(…) { … }` with a block that leaves is
//! `let Some(x) = f(…) else { … };`.

use sima::ast::{
    Bind, Block, Callee, Cond, DataRef, Function, LetCall, Meta, NodeExpr, OnFalse, Otherwise, Place, Stmt, StmtKind,
};
use simantics_asm::owner::TEMP;

use crate::Env;

/// Rewrites the calls in `f`; returns how many it rewrote.
pub fn introduce(f: &mut Function, env: &dyn Env) -> usize {
    let slotted: Vec<bool> = f.vars.iter().map(|v| v.slot.is_some()).collect();
    rewrite(&mut f.body, env, &slotted)
}

fn rewrite(b: &mut Block, env: &dyn Env, slotted: &[bool]) -> usize {
    let mut count = 0;
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            count += rewrite(inner, env, slotted);
        }
    }
    let mut i = 0;
    while i < b.stmts.len() {
        if let Some((l, n)) = let_call(&b.stmts, i, env, slotted) {
            b.stmts[i].kind = StmtKind::LetCall(Box::new(l));
            b.stmts.drain(i + 1..i + 1 + n);
            count += 1;
        }
        i += 1;
    }
    count
}

/// The call at `i` with the `let`s after it that bind its results, and how many those are.
fn let_call(stmts: &[Stmt], i: usize, env: &dyn Env, slotted: &[bool]) -> Option<(LetCall, usize)> {
    let s = &stmts[i];
    if s.label.is_some() {
        return None;
    }
    let (call, otherwise) = match &s.kind {
        StmtKind::Eval(e, OnFalse::Error) => (e, Otherwise::Error),
        StmtKind::Eval(e, OnFalse::Return) => (e, Otherwise::Return),
        StmtKind::If(Cond::Not(c), then, None) if leaves(then) => match &**c {
            Cond::Node(e) => (e, Otherwise::Else(then.clone())),
            _ => return None,
        },
        _ => return None,
    };
    let NodeExpr::Call(c) = call else { return None };
    let id = match c.callee {
        Callee::Id(id) => id,
        Callee::Name(_) => c.tree.0?,
    };
    let mask = env.result_temps(id)?;
    let temps: Vec<u16> = (0..8).filter(|k| mask & (1 << k) != 0).collect();
    let mut binds: Vec<Bind> = temps
        .iter()
        .map(|&t| Bind {
            var: None,
            temp: Meta(t),
            at: Meta::default(),
        })
        .collect();
    // The next result a copy may take.
    let mut next = 0;
    let mut n = 0;
    for s in &stmts[i + 1..] {
        let StmtKind::Let(k, Some(a)) = s.kind else { break };
        let Place::Ref(r) = a.rhs else { break };
        let Some(p) = temps.iter().position(|&t| r == DataRef::new(TEMP, t)) else {
            break;
        };
        if s.label.is_some() || a.op != 0x05 || a.lhs != Place::Var(k) || p < next || slotted[k as usize] {
            break;
        }
        binds[p].var = Some(k);
        binds[p].at = a.at;
        next = p + 1;
        n += 1;
    }
    (n > 0).then(|| {
        (
            LetCall {
                binds,
                call: call.clone(),
                otherwise,
            },
            n,
        )
    })
}

/// Whether a block always leaves: it ends in a jump or an exit.
fn leaves(b: &Block) -> bool {
    b.tail.is_some()
        || matches!(
            b.stmts.last().map(|s| &s.kind),
            Some(
                StmtKind::Return(_)
                    | StmtKind::Break(_)
                    | StmtKind::Continue(_)
                    | StmtKind::Goto(_)
                    | StmtKind::Error
                    | StmtKind::FallOffEnd
            )
        )
}
