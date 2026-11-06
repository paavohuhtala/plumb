//! Variables' types (`docs/annotated-decompile.md`, "Types"). A variable's type is the first of:
//! its annotation; what the declarations around it give (the tree's parameter types, a callee's
//! result types); and what the decompiler infers itself (a copy of `stack.id` is an `Object`).
//! A type spreads along copies inside the tree. Two types of the same standing that disagree
//! leave the variable untyped, and the conflict is reported.

use std::collections::{BTreeMap, BTreeSet};

use sima::ast::{Assign, Block, DefSite, Function, NodeExpr, Place, StmtKind, Type};
use sima::print::SlotKind;
use simantics_asm::owner::{PARAM, STACK_ID, TEMP};

use crate::Env;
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
pub fn introduce(f: &mut Function, annotations: &Annotations, webs: &Webs, env: &dyn Env) -> Vec<Conflict> {
    let annotated = |kind: SlotKind, index: u16, site: DefSite| {
        annotations
            .types
            .iter()
            .filter(|&(&(k, i, _), _)| k == kind && i == index)
            .find(|&(&(k, i, s), _)| resolve(webs, k, i, s) == Some(site))
            .map(|(_, t)| t.clone())
    };
    fn loops(b: &mut Block, annotated: &dyn Fn(SlotKind, u16, DefSite) -> Option<Type>) {
        for s in &mut b.stmts {
            if let StmtKind::For(l) = &mut s.kind {
                l.ty = l
                    .web
                    .0
                    .and_then(|site| annotated(SlotKind::Stack, 0, site))
                    .and_then(Type::stored);
            }
            for inner in s.kind.blocks_mut() {
                loops(inner, annotated);
            }
        }
    }
    loops(&mut f.body, &annotated);
    let n = f.vars.len();
    if n == 0 {
        return Vec::new();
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
    let mut conflicts = Vec::new();
    for (v, s) in state.into_iter().enumerate() {
        match s {
            State::Typed(_, t) if declared[v] => f.vars[v].ty = t.stored(),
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

struct Walk<'a> {
    f: &'a Function,
    env: &'a dyn Env,
    webs: &'a Webs,
    annotated: &'a dyn Fn(SlotKind, u16, DefSite) -> Option<Type>,
}

impl Walk<'_> {
    /// `stack` is the type of the loop object the code is in.
    fn block(&self, b: &Block, stack: Option<&Type>, edges: &mut Vec<(u16, Source)>, declared: &mut [bool]) {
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
                    let own = l.web.0.and_then(|site| (self.annotated)(SlotKind::Stack, 0, site));
                    self.block(&l.body, own.as_ref(), edges, declared);
                    continue;
                }
                _ => {}
            }
            for inner in s.kind.blocks() {
                self.block(inner, stack, edges, declared);
            }
        }
    }

    fn assign(&self, a: &Assign, stack: Option<&Type>, edges: &mut Vec<(u16, Source)>) {
        let Place::Var(v) = a.lhs else { return };
        if a.op != 0x05 {
            return;
        }
        let source = match a.rhs {
            Place::Var(u) => Source::Var(u),
            Place::Ref(r) if r.owner == PARAM => match self.f.param_types.get(usize::from(r.value)) {
                Some(Some(t)) => Source::Type(DECLARED, t.clone()),
                _ => return,
            },
            Place::Ref(r) if r.owner == STACK_ID && r.value == 0 => match stack {
                Some(t) => Source::Type(ANNOTATED, t.clone()),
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
