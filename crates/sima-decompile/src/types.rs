//! Variables' types (`docs/annotated-decompile.md`, "Types"). A variable's type is the first of:
//! its annotation; what the declarations around it give (the tree's parameter types, a callee's
//! result types); and what the decompiler infers itself (a copy of `stack.id` is an `Object`).
//! A type spreads along copies inside the tree. Two types of the same standing that disagree
//! leave the variable untyped, and the conflict is reported. A variable of an object type that
//! is also assigned 0, no object, is an `Option` of it.
//!
//! A loop's object takes its annotated type, or else the interface whose methods the loop
//! calls on it, where one interface has them all. A method of no interface the annotated type
//! is, or methods no one interface has, is a conflict.

use std::collections::{BTreeMap, BTreeSet};

use sima::ast::{Assign, Block, Callee, Cond, DefSite, ExprOp, Function, NodeExpr, Place, StmtKind, Type};
use sima::print::SlotKind;
use simantics_asm::owner::{LITERAL, PARAM, STACK_ID, TEMP};

use crate::Program;
use crate::vars::Webs;

/// What annotations say about a tree's variables, by address: the slot and the lowest node
/// defining its web, or any other node of the web, which resolves to it.
#[derive(Debug, Clone, Default)]
pub struct Annotations {
    pub types: BTreeMap<(SlotKind, u16, DefSite), Type>,
}

/// A variable whose types disagree, by its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub kind: SlotKind,
    pub index: u16,
    pub def: DefSite,
    pub types: Vec<Type>,
}

/// The web an address names: the web of the slot at that node (which defines or reads it), or
/// the slot's web live from entry. Stack-object webs aren't in `webs` and resolve to themselves.
pub fn resolve(webs: &Webs, kind: SlotKind, index: u16, site: DefSite) -> Option<DefSite> {
    match (kind, site) {
        (SlotKind::Stack, s) => Some(s),
        (_, DefSite::Node(n)) => webs.get(&(n, kind, index)).copied(),
        (_, DefSite::Entry) => webs
            .iter()
            .any(|(&(_, k, i), &d)| k == kind && i == index && d == DefSite::Entry)
            .then_some(DefSite::Entry),
    }
}

/// Standing: annotations, declarations, the decompiler's own inference.
const ANNOTATED: u8 = 0;
const DECLARED: u8 = 1;
const INFERRED: u8 = 2;

enum Source {
    Var(u16),
    Type(u8, Type),
}

#[derive(Clone)]
enum State {
    None,
    Typed(u8, Type),
    Conflict(BTreeSet<Type>),
}

/// Gives the loops' objects their annotated types and the variables `let` declares their
/// types; returns the conflicts.
pub fn introduce(f: &mut Function, annotations: &Annotations, webs: &Webs, env: &dyn Program) -> Vec<Conflict> {
    let annotated = |kind: SlotKind, index: u16, site: DefSite| {
        annotations
            .types
            .iter()
            .filter(|&(&(k, i, _), _)| k == kind && i == index)
            .find(|&(&(k, i, s), _)| resolve(webs, k, i, s) == Some(site))
            .map(|(_, t)| t.clone())
    };
    fn loops(
        b: &mut Block,
        annotated: &dyn Fn(SlotKind, u16, DefSite) -> Option<Type>,
        types: Option<&sima::types::Types>,
        conflicts: &mut Vec<Conflict>,
    ) {
        for s in &mut b.stmts {
            if let StmtKind::For(l) = &mut s.kind {
                let own = l.web.0.and_then(|site| annotated(SlotKind::Stack, 0, site));
                let mut called = Vec::new();
                methods(&l.body, &mut called);
                let sets: Vec<BTreeSet<&str>> = match types {
                    Some(ts) => called.iter().map(|m| ts.interfaces_with(m)).collect(),
                    None => Vec::new(),
                };
                let mut clash: BTreeSet<Type> = BTreeSet::new();
                l.ty = match own {
                    Some(t) => {
                        for set in sets
                            .iter()
                            .filter(|s| !matches!(&t, Type::Name(n) if s.contains(n.as_str())))
                        {
                            clash.insert(t.clone());
                            clash.extend(set.iter().map(|&n| Type::Name(n.to_owned())));
                        }
                        Some(t)
                    }
                    None => {
                        let mut common: Option<BTreeSet<&str>> = None;
                        for set in &sets {
                            common = Some(match common {
                                None => set.clone(),
                                Some(c) => c.intersection(set).copied().collect(),
                            });
                        }
                        match common {
                            Some(c) if c.len() == 1 => c.first().map(|&n| Type::Name(n.to_owned())),
                            Some(c) if c.is_empty() => {
                                clash.extend(sets.iter().flatten().map(|&n| Type::Name(n.to_owned())));
                                None
                            }
                            _ => None,
                        }
                    }
                }
                .and_then(Type::stored);
                if let (false, Some(def)) = (clash.is_empty(), l.web.0) {
                    conflicts.push(Conflict {
                        kind: SlotKind::Stack,
                        index: 0,
                        def,
                        types: clash.into_iter().collect(),
                    });
                }
            }
            for inner in s.kind.blocks_mut() {
                loops(inner, annotated, types, conflicts);
            }
        }
    }
    let mut conflicts = Vec::new();
    loops(&mut f.body, &annotated, env.types(), &mut conflicts);
    let n = f.vars.len();
    if n == 0 {
        return conflicts;
    }
    let mut state = vec![State::None; n];
    let mut fixed = vec![false; n];
    for (v, var) in f.vars.iter().enumerate() {
        if let Some((slot, site)) = var.web.0
            && let Some(t) = annotated(SlotKind::Local, slot, site)
        {
            state[v] = State::Typed(ANNOTATED, t);
            fixed[v] = true;
        }
    }
    let mut edges: Vec<(u16, Source)> = Vec::new();
    let mut declared: Vec<bool> = vec![false; n];
    let nullable = nullable(&f.body, n);
    let cx = Walk {
        f,
        env,
        webs,
        annotated: &annotated,
    };
    cx.block(&f.body, None, &mut edges, &mut declared);
    // Spreads to a fixpoint: a variable only ever gains a type of better standing or a conflict.
    let mut changed = true;
    while changed {
        changed = false;
        for (v, source) in &edges {
            let v = *v as usize;
            if fixed[v] {
                continue;
            }
            let (rank, t) = match source {
                Source::Var(u) => match &state[*u as usize] {
                    State::Typed(r, t) => (*r, t.clone()),
                    _ => continue,
                },
                Source::Type(r, t) => (*r, t.clone()),
            };
            let next = match &state[v] {
                State::None => State::Typed(rank, t),
                State::Typed(r, _) if rank < *r => State::Typed(rank, t),
                State::Typed(r, u) if rank == *r && *u != t => State::Conflict([u.clone(), t].into()),
                State::Conflict(ts) if !ts.contains(&t) => {
                    let mut ts = ts.clone();
                    ts.insert(t);
                    State::Conflict(ts)
                }
                _ => continue,
            };
            state[v] = next;
            changed = true;
        }
    }
    for (v, s) in state.into_iter().enumerate() {
        match s {
            State::Typed(_, t) if declared[v] => {
                let object = match &t {
                    Type::Name(n) => {
                        n == "Object" || n == "Person" || env.types().is_some_and(|ts| ts.object(&t).is_some())
                    }
                    _ => false,
                };
                let t = if object && nullable[v] {
                    Type::Option(Box::new(t))
                } else {
                    t
                };
                f.vars[v].ty = t.stored();
            }
            State::Conflict(ts) => {
                if let Some((index, def)) = f.vars[v].web.0 {
                    conflicts.push(Conflict {
                        kind: SlotKind::Local,
                        index,
                        def,
                        types: ts.into_iter().collect(),
                    });
                }
            }
            _ => {}
        }
    }
    conflicts
}

/// Which of `n` variables `b` assigns the literal 0.
fn nullable(b: &Block, n: usize) -> Vec<bool> {
    fn walk(b: &Block, out: &mut [bool]) {
        for s in &b.stmts {
            let a = match &s.kind {
                StmtKind::Assign(a) => Some(a),
                StmtKind::Let(_, Some(a)) => Some(a),
                _ => None,
            };
            if let Some(Assign {
                lhs: Place::Var(v),
                op: ExprOp::Assign,
                rhs: Place::Ref(r),
                ..
            }) = a
                && r.owner == LITERAL
                && r.value == 0
            {
                out[*v as usize] = true;
            }
            for inner in s.kind.blocks() {
                walk(inner, out);
            }
        }
    }
    let mut out = vec![false; n];
    walk(b, &mut out);
    out
}

/// The methods `b` calls on the stack object, outside the loops in it, which have their own.
fn methods(b: &Block, out: &mut Vec<String>) {
    fn expr(e: &NodeExpr, out: &mut Vec<String>) {
        if let NodeExpr::Call(c) = e
            && let Callee::Method { name, .. } = &c.callee
        {
            out.push(name.clone());
        }
    }
    fn cond(c: &Cond, out: &mut Vec<String>) {
        match c {
            Cond::Node(e) => expr(e, out),
            Cond::Not(c) => cond(c, out),
            Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| cond(c, out)),
            Cond::True | Cond::False | Cond::Values(_) | Cond::Chance(_) => {}
        }
    }
    for s in &b.stmts {
        match &s.kind {
            StmtKind::For(_) => continue,
            StmtKind::Eval(e, _) => expr(e, out),
            StmtKind::LetCall(l) => expr(&l.call, out),
            StmtKind::If(c, ..) | StmtKind::While(c, _) | StmtKind::Assert(c) | StmtKind::Return(c) => cond(c, out),
            _ => {}
        }
        for inner in s.kind.blocks() {
            methods(inner, out);
        }
    }
    if let Some(c) = &b.tail {
        cond(c, out);
    }
}

struct Walk<'a> {
    f: &'a Function,
    env: &'a dyn Program,
    webs: &'a Webs,
    annotated: &'a dyn Fn(SlotKind, u16, DefSite) -> Option<Type>,
}

impl Walk<'_> {
    /// `stack` is the type of the loop object the code is in.
    fn block(&self, b: &Block, stack: Option<(u8, &Type)>, edges: &mut Vec<(u16, Source)>, declared: &mut [bool]) {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Let(v, init) => {
                    declared[*v as usize] = true;
                    if let Some(a) = init {
                        self.assign(a, stack, edges);
                    }
                }
                StmtKind::Assign(a) => self.assign(a, stack, edges),
                StmtKind::LetCall(l) => {
                    let types: Vec<Option<Type>> = match &l.call {
                        NodeExpr::Call(c) => match &c.callee {
                            sima::ast::Callee::Method { .. } => {
                                c.dynamic.0.as_ref().map_or(Vec::new(), |d| d.types.clone())
                            }
                            callee => {
                                let tree = match callee {
                                    sima::ast::Callee::Id(id) => Some(*id),
                                    _ => c.tree.0,
                                };
                                let decl = tree.and_then(|t| self.env.declaration(t)).and_then(Result::ok);
                                decl.as_ref()
                                    .and_then(|d| d.results.as_ref())
                                    .map_or(Vec::new(), |r| r.types.iter().map(|t| t.clone().stored()).collect())
                            }
                        },
                        _ => Vec::new(),
                    };
                    for (b, t) in l.binds.iter().zip(types) {
                        if let (Some(v), Some(t)) = (b.var, t) {
                            edges.push((v, Source::Type(DECLARED, t)));
                        }
                    }
                }
                StmtKind::For(l) => {
                    let annotated = l.web.0.and_then(|site| (self.annotated)(SlotKind::Stack, 0, site));
                    let own = match (&annotated, &l.ty) {
                        (Some(t), _) => Some((ANNOTATED, t)),
                        (None, Some(t)) => Some((DECLARED, t)),
                        (None, None) => None,
                    };
                    self.block(&l.body, own, edges, declared);
                    continue;
                }
                _ => {}
            }
            for inner in s.kind.blocks() {
                self.block(inner, stack, edges, declared);
            }
        }
    }

    fn assign(&self, a: &Assign, stack: Option<(u8, &Type)>, edges: &mut Vec<(u16, Source)>) {
        let Place::Var(v) = a.lhs else { return };
        if a.op != ExprOp::Assign {
            return;
        }
        let source = match a.rhs {
            Place::Var(u) => Source::Var(u),
            Place::Ref(r) if r.owner == PARAM => match self.f.param_types.get(usize::from(r.value)) {
                Some(Some(t)) => Source::Type(DECLARED, t.clone()),
                _ => return,
            },
            Place::Ref(r) if r.owner == STACK_ID && r.value == 0 => match stack {
                Some((rank, t)) => Source::Type(rank, t.clone()),
                None => Source::Type(INFERRED, Type::Name("Object".to_owned())),
            },
            Place::Ref(r) if r.owner == TEMP => {
                let at = a.at.0.node;
                let site = at.and_then(|n| self.webs.get(&(n, SlotKind::Temp, r.value)).copied());
                match site.and_then(|s| (self.annotated)(SlotKind::Temp, r.value, s)) {
                    Some(t) => Source::Type(ANNOTATED, t),
                    None => return,
                }
            }
            _ => return,
        };
        edges.push((v, source));
    }
}
