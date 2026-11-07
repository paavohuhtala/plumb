//! Calls of `#[inline]` wrappers, expanded to the wrappers' bodies before lowering.

use std::borrow::Cow;

use sima::ast::{Block, CallArgs, Callee, Cond, Function, Marks, NodeExpr, OnFalse, Origin, Stmt, StmtKind};
use sima::wrapper::{self, Wrapper};

use sima::program::Program;

/// `f` with every wrapper call expanded; `f` itself when it calls none.
pub fn expand<'f>(f: &'f Function, callees: &dyn Program) -> Result<Cow<'f, Function>, String> {
    if !calls_wrapper(&f.body, callees) {
        return Ok(Cow::Borrowed(f));
    }
    let mut f = f.clone();
    block(&mut f.body, callees)?;
    Ok(Cow::Owned(f))
}

/// The wrapper a call names: a name no tree has.
fn wrapper_of(callee: &Callee, callees: &dyn Program) -> Option<std::sync::Arc<Wrapper>> {
    match callee {
        Callee::Name(n) if callees.tree_named(n).is_none() => callees.wrapper(n),
        _ => None,
    }
}

fn calls_wrapper(b: &Block, callees: &dyn Program) -> bool {
    let mut found = false;
    let mut look = |e: &NodeExpr| {
        found |= matches!(e, NodeExpr::Call(c) if wrapper_of(&c.callee, callees).is_some());
    };
    visit(b, &mut look);
    found
}

fn visit(b: &Block, f: &mut dyn FnMut(&NodeExpr)) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Eval(e, _) => f(e),
            StmtKind::LetCall(l) => f(&l.call),
            StmtKind::If(c, ..) | StmtKind::While(c, _) | StmtKind::Assert(c) | StmtKind::Return(c) => cond_visit(c, f),
            _ => {}
        }
        for inner in s.kind.blocks() {
            visit(inner, f);
        }
    }
    if let Some(c) = &b.tail {
        cond_visit(c, f);
    }
}

fn cond_visit(c: &Cond, f: &mut dyn FnMut(&NodeExpr)) {
    match c {
        Cond::Node(e) => f(e),
        Cond::Not(c) => cond_visit(c, f),
        Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| cond_visit(c, f)),
        _ => {}
    }
}

fn block(b: &mut Block, callees: &dyn Program) -> Result<(), String> {
    let mut out = Vec::with_capacity(b.stmts.len());
    for mut s in std::mem::take(&mut b.stmts) {
        for inner in s.kind.blocks_mut() {
            block(inner, callees)?;
        }
        match &mut s.kind {
            StmtKind::If(c, ..) | StmtKind::While(c, _) | StmtKind::Assert(c) | StmtKind::Return(c) => {
                cond(c, callees)?
            }
            StmtKind::LetCall(l) => {
                if let NodeExpr::Call(c) = &l.call
                    && let Some(w) = wrapper_of(&c.callee, callees)
                {
                    return Err(format!("`{}` is a wrapper, which has no results", w.name));
                }
            }
            _ => {}
        }
        if let StmtKind::Eval(NodeExpr::Call(c), on) = &s.kind
            && let Some(w) = wrapper_of(&c.callee, callees)
        {
            let mut body = w.expand(args(&w, &c.args)?)?;
            if w.returns {
                match body.tail.take() {
                    Some(Cond::Node(e)) => body.stmts.push(Stmt::new(StmtKind::Eval(e, *on))),
                    _ => {
                        return Err(format!(
                            "`{}` ends in a condition of several nodes, so it goes in `if`",
                            w.name
                        ));
                    }
                }
            } else {
                match body.stmts.last_mut().map(|s| &mut s.kind) {
                    Some(StmtKind::Eval(_, last)) => *last = wrapper::on_false(*last, *on)?,
                    _ if *on != OnFalse::Error => {
                        return Err(format!("`{}` ends in an assignment, which has no false exit", w.name));
                    }
                    _ => {}
                }
            }
            mark(&mut body, c.marks, &w)?;
            origins(&mut body, c.at.0);
            let mut stmts = body.stmts.into_iter();
            if let Some(mut first) = stmts.next() {
                first.label = s.label.take();
                out.push(first);
            }
            out.extend(stmts);
            continue;
        }
        out.push(s);
    }
    b.stmts = out;
    if let Some(c) = &mut b.tail {
        cond(c, callees)?;
    }
    Ok(())
}

fn cond(c: &mut Cond, callees: &dyn Program) -> Result<(), String> {
    match c {
        Cond::Node(NodeExpr::Call(call)) => {
            let Some(w) = wrapper_of(&call.callee, callees) else {
                return Ok(());
            };
            if !w.returns {
                return Err(format!("`{}` returns nothing, so it is no condition", w.name));
            }
            let mut body = w.expand(args(&w, &call.args)?)?;
            if !body.stmts.is_empty() {
                return Err(format!(
                    "`{}` has statements before its condition, so it is a statement",
                    w.name
                ));
            }
            mark(&mut body, call.marks, &w)?;
            origins(&mut body, call.at.0);
            *c = body.tail.expect("a wrapper returning `bool` ends in a condition");
            Ok(())
        }
        Cond::Not(inner) => cond(inner, callees),
        Cond::And(v) | Cond::Or(v) => v.iter_mut().try_for_each(|c| cond(c, callees)),
        _ => Ok(()),
    }
}

fn args<'a>(w: &Wrapper, args: &'a CallArgs) -> Result<&'a [sima::ast::Place], String> {
    match args {
        CallArgs::List(v) => Ok(v),
        _ => Err(format!("`{}` is a wrapper, whose arguments are listed", w.name)),
    }
}

/// Puts a call's `await` and `@n` on the body: `await` where the body has one, and the anchor
/// on the body's one node that waits, or its one primitive or call.
fn mark(body: &mut Block, marks: Marks, w: &Wrapper) -> Result<(), String> {
    let mut nodes: Vec<&mut Marks> = Vec::new();
    collect(body, &mut nodes);
    let waits = nodes.iter().filter(|m| m.awaits).count();
    match (marks.awaits, waits > 0) {
        (false, true) => return Err("this can yield, so it's written with `await`".to_owned()),
        (true, false) => return Err("this can't yield, so it takes no `await`".to_owned()),
        _ => {}
    }
    if let Some(n) = marks.anchor {
        let target = match (waits, nodes.len()) {
            (1, _) => nodes.into_iter().find(|m| m.awaits),
            (0, 1) => nodes.into_iter().next(),
            _ => None,
        };
        let Some(m) = target else {
            return Err(format!(
                "`@n{n}` goes on a wrapper with one node that waits, or one primitive or call; `{}` has another number",
                w.name
            ));
        };
        m.anchor = Some(n);
    }
    Ok(())
}

fn collect<'b>(b: &'b mut Block, out: &mut Vec<&'b mut Marks>) {
    for s in &mut b.stmts {
        match &mut s.kind {
            StmtKind::Eval(e, _) => node_marks(e, out),
            StmtKind::If(c, a, b) => {
                cond_marks(c, out);
                collect(a, out);
                if let Some(b) = b {
                    collect(b, out);
                }
            }
            StmtKind::Assert(c) => cond_marks(c, out),
            _ => {}
        }
    }
    if let Some(c) = &mut b.tail {
        cond_marks(c, out);
    }
}

fn cond_marks<'b>(c: &'b mut Cond, out: &mut Vec<&'b mut Marks>) {
    match c {
        Cond::Node(e) => node_marks(e, out),
        Cond::Not(c) => cond_marks(c, out),
        Cond::And(v) | Cond::Or(v) => v.iter_mut().for_each(|c| cond_marks(c, out)),
        _ => {}
    }
}

fn node_marks<'b>(e: &'b mut NodeExpr, out: &mut Vec<&'b mut Marks>) {
    match e {
        NodeExpr::Call(c) => out.push(&mut c.marks),
        NodeExpr::Intrinsic(i) => out.push(&mut i.marks),
        _ => {}
    }
}

/// Gives every node of an expanded body the call's origin, so its nodes map to the call.
fn origins(b: &mut Block, at: Origin) {
    for s in &mut b.stmts {
        match &mut s.kind {
            StmtKind::Assign(a) => a.at.0 = at,
            StmtKind::Eval(e, _) => node_origin(e, at),
            StmtKind::Assert(c) => cond_origins(c, at),
            StmtKind::If(c, a, b) => {
                cond_origins(c, at);
                origins(a, at);
                if let Some(b) = b {
                    origins(b, at);
                }
            }
            _ => {}
        }
    }
    if let Some(c) = &mut b.tail {
        cond_origins(c, at);
    }
}

fn cond_origins(c: &mut Cond, at: Origin) {
    match c {
        Cond::Node(e) => node_origin(e, at),
        Cond::Not(c) => cond_origins(c, at),
        Cond::And(v) | Cond::Or(v) => v.iter_mut().for_each(|c| cond_origins(c, at)),
        Cond::Values(v) => v.iter_mut().for_each(|a| a.at.0 = at),
        Cond::Chance(ch) => {
            ch.random.at.0 = at;
            ch.cmp.at.0 = at;
        }
        Cond::True | Cond::False => {}
    }
}

fn node_origin(e: &mut NodeExpr, at: Origin) {
    match e {
        NodeExpr::Compare(c) => c.at.0 = at,
        NodeExpr::Method(m) => m.at.0 = at,
        NodeExpr::Call(c) => c.at.0 = at,
        NodeExpr::Intrinsic(i) => i.at.0 = at,
    }
}
