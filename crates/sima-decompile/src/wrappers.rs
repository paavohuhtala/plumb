//! `#[inline]` wrappers recognised: a node that is a wrapper's one-node body, with places and
//! numbers for its parameters, becomes a call of the wrapper.
//!
//! A wrapper's primitive is compiled and decompiled once, so it compares in the form the
//! decompiler gives nodes whatever its source wrote. A wrapper whose node writes a temp or a
//! local of its own isn't recognised: its callers might read the value afterwards.

use std::collections::HashMap;
use std::sync::Arc;

use plumb_resources::bhav::{Bhav, FILENAME_LEN, Target};
use sima::ast::*;
use sima::wrapper::{Wrapper, WrapperNode, fields, number, numeric};
use simantics_asm::Context;
use simantics_asm::owner::{DataRef, LITERAL, PARAM};
use simantics_asm::prim::{Field, Kind};
use simantics_ir::semantics::{Slot, effects};

use crate::Program;
use crate::node::{Form, Nodes};

/// A wrapper as the decompiler matches it.
pub struct Pattern {
    wrapper: Arc<Wrapper>,
    node: PatternNode,
    /// The fields of the primitive whose numbers are parameters, with the parameter.
    numbers: Vec<(&'static Field, u16)>,
}

enum PatternNode {
    Assign(Assign),
    Node(NodeExpr, OnFalse),
}

impl Pattern {
    /// The pattern of a wrapper whose body is one node it can match.
    pub fn new(wrapper: Arc<Wrapper>) -> Option<Self> {
        let (node, numbers) = match wrapper.node()? {
            WrapperNode::Assign(a) => (PatternNode::Assign(*a), Vec::new()),
            WrapperNode::Node(NodeExpr::Intrinsic(i), on_false) => {
                let (i, numbers) = canonical(i)?;
                (PatternNode::Node(NodeExpr::Intrinsic(i), on_false), numbers)
            }
            WrapperNode::Node(e @ (NodeExpr::Compare(_) | NodeExpr::Method(_)), on_false) => {
                (PatternNode::Node(e.clone(), on_false), Vec::new())
            }
            WrapperNode::Node(NodeExpr::Call(_), _) => return None,
        };
        Some(Self { wrapper, node, numbers })
    }

    /// What a node is filed under, so a node is tried only against patterns it could match.
    fn key(&self) -> Key {
        match &self.node {
            PatternNode::Assign(a) => Key::Assign(a.op),
            PatternNode::Node(e, _) => key(e),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Assign(ExprOp),
    Compare(ExprOp),
    Method(ExprOp),
    Intrinsic(String),
    None,
}

fn key(e: &NodeExpr) -> Key {
    match e {
        NodeExpr::Compare(c) => Key::Compare(c.op.code()),
        NodeExpr::Method(m) => Key::Method(m.op),
        NodeExpr::Intrinsic(i) => Key::Intrinsic(i.name.clone()),
        NodeExpr::Call(_) => Key::None,
    }
}

/// An environment that names nothing, for decompiling a wrapper's node.
struct Bare;

impl Program for Bare {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }
}

/// The primitive as the decompiler writes it, and the fields whose numbers are parameters,
/// left out of it; `None` if it can't be matched.
fn canonical(i: &Intrinsic) -> Option<(Intrinsic, Vec<(&'static Field, u16)>)> {
    let fields = fields(&i.name)?;
    let mut numbers = Vec::new();
    let mut i = i.clone();
    for a in &mut i.args {
        let Arg::Named(name, value) = a else { continue };
        let ArgValue::Place(Place::Ref(r)) = value else {
            continue;
        };
        let f = fields.iter().find(|f| f.name == name)?;
        if r.owner == PARAM && numeric(f) {
            numbers.push((f, r.value));
            *value = number(f, &Place::Ref(DataRef::new(LITERAL, 1)))?;
        }
    }
    let op = sima_compile::encode(&NodeExpr::Intrinsic(i.clone())).ok()?;
    let node = simantics_ir::Node {
        opcode: op.opcode,
        version: op.version,
        op: simantics_ir::Op::decode(op.opcode, op.version, &op.operands, sima_compile::FORMAT),
        on_true: Target::True,
        on_false: Target::False,
        operands: op.operands,
    };
    // A node that writes a temp or a local of its own leaves a value its callers might read.
    let e = effects(&node, None);
    let own = |s: Slot| e.write_of(s).is_some();
    if (0..8).any(|t| own(Slot::Temp(t))) || own(Slot::AnyTemp) || own(Slot::AnyLocal) {
        return None;
    }
    if (0..256).any(|l| own(Slot::Local(l))) {
        return None;
    }
    let bhav = Bhav {
        filename: [0; FILENAME_LEN],
        format: sima_compile::FORMAT,
        tree_type: 0,
        arg_count: 0,
        local_count: 0,
        header_flag: 0,
        tree_version: 0,
        cache_flags: None,
        nodes: Vec::new(),
        trailing: Vec::new(),
    };
    let nodes = Nodes {
        bhav: &bhav,
        env: &Bare,
        own_scope: None,
    };
    let Form::Expr(NodeExpr::Intrinsic(mut c)) = nodes.form(0, &node, i.marks) else {
        return None;
    };
    c.args
        .retain(|a| !matches!(a, Arg::Named(n, _) | Arg::Flag(n) if numbers.iter().any(|(f, _)| f.name == n)));
    Some((c, numbers))
}

/// Replaces every node of `f` that a wrapper's body is with a call of the wrapper; the number
/// of calls.
pub fn introduce(f: &mut Function, env: &dyn Program) -> usize {
    let wrappers = env.wrappers();
    if wrappers.is_empty() {
        return 0;
    }
    let mut patterns: Vec<Pattern> = wrappers.into_iter().filter_map(Pattern::new).collect();
    // The most specific first: fewer parameters, then more arguments fixed.
    patterns.sort_by_key(|p| {
        (
            p.wrapper.params.len(),
            std::cmp::Reverse(fixed(p)),
            p.wrapper.name.clone(),
        )
    });
    let mut by_key: HashMap<Key, Vec<&Pattern>> = HashMap::new();
    for p in &patterns {
        by_key.entry(p.key()).or_default().push(p);
    }
    let mut n = 0;
    block(&mut f.body, &by_key, &mut n);
    n
}

fn fixed(p: &Pattern) -> usize {
    match &p.node {
        PatternNode::Node(NodeExpr::Intrinsic(i), _) => i.args.len(),
        _ => 0,
    }
}

fn block(b: &mut Block, patterns: &HashMap<Key, Vec<&Pattern>>, n: &mut usize) {
    for s in &mut b.stmts {
        for inner in s.kind.blocks_mut() {
            block(inner, patterns, n);
        }
        match &mut s.kind {
            StmtKind::Assign(a) => {
                let found = patterns.get(&Key::Assign(a.op)).into_iter().flatten().find_map(|p| {
                    let PatternNode::Assign(pa) = &p.node else { return None };
                    let mut binds = vec![None; p.wrapper.params.len()];
                    (unify(&pa.lhs, &a.lhs, &mut binds) && unify(&pa.rhs, &a.rhs, &mut binds))
                        .then(|| call(p, binds, Marks::default(), a.at))
                        .flatten()
                });
                if let Some(c) = found {
                    s.kind = StmtKind::Eval(NodeExpr::Call(c), OnFalse::Error);
                    *n += 1;
                }
            }
            StmtKind::Eval(e, on) => {
                let found = patterns.get(&key(e)).into_iter().flatten().find_map(|p| {
                    let PatternNode::Node(pe, pon) = &p.node else {
                        return None;
                    };
                    let on = match (pon, *on) {
                        (OnFalse::Ignore, OnFalse::Ignore) => OnFalse::Error,
                        (OnFalse::Ignore, _) => return None,
                        (_, on) => on,
                    };
                    Some((node_call(p, pe, e)?, on))
                });
                if let Some((c, on_false)) = found {
                    *e = NodeExpr::Call(c);
                    *on = on_false;
                    *n += 1;
                }
            }
            StmtKind::If(c, ..) | StmtKind::While(c, _) | StmtKind::Assert(c) | StmtKind::Return(c) => {
                cond(c, patterns, n)
            }
            _ => {}
        }
    }
    if let Some(c) = &mut b.tail {
        cond(c, patterns, n);
    }
}

fn cond(c: &mut Cond, patterns: &HashMap<Key, Vec<&Pattern>>, n: &mut usize) {
    let find = |e: &NodeExpr| {
        patterns.get(&key(e)).into_iter().flatten().find_map(|p| {
            let PatternNode::Node(pe, OnFalse::Error) = &p.node else {
                return None;
            };
            if !p.wrapper.returns {
                return None;
            }
            node_call(p, pe, e)
        })
    };
    match c {
        Cond::Node(e) => {
            if let Some(call) = find(e) {
                *e = NodeExpr::Call(call);
                *n += 1;
            } else if let NodeExpr::Compare(cmp) = e
                && let Some(call) = find(&NodeExpr::Compare(cmp.negated()))
            {
                // Conditions keep comparisons negated: `a != b` is `!f()` of `f() { a == b }`.
                *c = Cond::Not(Box::new(Cond::Node(NodeExpr::Call(call))));
                *n += 1;
            }
        }
        Cond::Not(c) => cond(c, patterns, n),
        Cond::And(v) | Cond::Or(v) => v.iter_mut().for_each(|c| cond(c, patterns, n)),
        _ => {}
    }
}

/// The call of `p`'s wrapper that the node `e` is, if it is one.
fn node_call(p: &Pattern, pe: &NodeExpr, e: &NodeExpr) -> Option<Call> {
    let mut binds = vec![None; p.wrapper.params.len()];
    let (marks, at) = match (pe, e) {
        (NodeExpr::Compare(a), NodeExpr::Compare(b)) => {
            (a.op == b.op && unify(&a.lhs, &b.lhs, &mut binds) && unify(&a.rhs, &b.rhs, &mut binds))
                .then_some((Marks::default(), b.at))?
        }
        (NodeExpr::Method(a), NodeExpr::Method(b)) => {
            (a.op == b.op && unify(&a.lhs, &b.lhs, &mut binds) && unify(&a.rhs, &b.rhs, &mut binds))
                .then_some((Marks::default(), b.at))?
        }
        (NodeExpr::Intrinsic(a), NodeExpr::Intrinsic(b)) => {
            intrinsic(p, a, b, &mut binds).then_some((b.marks, b.at))?
        }
        _ => return None,
    };
    call(p, binds, marks, at)
}

/// Whether the primitive `b` is the pattern's `a`, binding the parameters.
fn intrinsic(p: &Pattern, a: &Intrinsic, b: &Intrinsic, binds: &mut [Option<Place>]) -> bool {
    if a.name != b.name || a.marks.awaits != b.marks.awaits {
        return false;
    }
    match (&a.out, &b.out) {
        (Some(x), Some(y)) if unify(x, y, binds) => {}
        (None, None) => {}
        _ => return false,
    }
    let mut rest: Vec<&Arg> = Vec::with_capacity(b.args.len());
    for arg in &b.args {
        let field = match arg {
            Arg::Named(n, _) | Arg::Flag(n) => p.numbers.iter().find(|(f, _)| f.name == n),
            _ => None,
        };
        match field {
            Some(&(f, param)) => {
                let Arg::Named(_, v) = arg else { return false };
                let Some(value) = value_of(f, v) else { return false };
                if !bind(param, Place::Ref(DataRef::new(LITERAL, value)), binds) {
                    return false;
                }
            }
            None => rest.push(arg),
        }
    }
    // A number left out has the field's default.
    for &(f, param) in &p.numbers {
        let given = b.args.iter().any(|arg| matches!(arg, Arg::Named(n, _) if n == f.name));
        if !given {
            let Ok(value) = u16::try_from(f.default.unwrap_or(0)) else {
                return false;
            };
            if !bind(param, Place::Ref(DataRef::new(LITERAL, value)), binds) {
                return false;
            }
        }
    }
    rest.len() == a.args.len() && a.args.iter().zip(rest).all(|(x, y)| arg(x, y, binds))
}

/// A numeric field's value as a literal's word.
fn value_of(f: &Field, v: &ArgValue) -> Option<u16> {
    let n: i64 = match (f.kind, v) {
        (_, ArgValue::Int(n)) => *n,
        (_, ArgValue::Hex(n, _)) => i64::from(*n),
        (Kind::Enum(_, names), ArgValue::Ident(name)) => i64::from(names.iter().find(|(_, s)| s == name)?.0),
        _ => return None,
    };
    if (-0x8000..=0xFFFF).contains(&n) {
        Some(n as u16)
    } else {
        None
    }
}

fn arg(a: &Arg, b: &Arg, binds: &mut [Option<Place>]) -> bool {
    match (a, b) {
        (Arg::Named(x, ArgValue::Place(p)), Arg::Named(y, ArgValue::Place(q))) => x == y && unify(p, q, binds),
        (Arg::Named(x, ArgValue::List(p)), Arg::Named(y, ArgValue::List(q))) => {
            x == y && p.len() == q.len() && p.iter().zip(q).all(|(p, q)| unify(p, q, binds))
        }
        (Arg::Positional(ArgValue::Place(p)), Arg::Positional(ArgValue::Place(q))) => unify(p, q, binds),
        _ => a == b,
    }
}

/// Whether the pattern's place `p` is `t`: a parameter binds to whatever `t` is, the same
/// each time.
fn unify(p: &Place, t: &Place, binds: &mut [Option<Place>]) -> bool {
    match p {
        Place::Ref(r) if r.owner == PARAM && (r.value as usize) < binds.len() => bind(r.value, *t, binds),
        p => p == t,
    }
}

fn bind(param: u16, t: Place, binds: &mut [Option<Place>]) -> bool {
    match &mut binds[param as usize] {
        Some(b) => *b == t,
        slot => {
            *slot = Some(t);
            true
        }
    }
}

/// The call, once every parameter is bound.
fn call(p: &Pattern, binds: Vec<Option<Place>>, marks: Marks, at: Meta<Origin>) -> Option<Call> {
    let args: Option<Vec<Place>> = binds.into_iter().collect();
    Some(Call {
        marks,
        callee: Callee::Name(p.wrapper.name.clone()),
        args: CallArgs::List(args?),
        note: Meta(None),
        tree: Meta(None),
        params: Meta(p.wrapper.param_types.clone()),
        dynamic: Meta(None),
        at,
    })
}
