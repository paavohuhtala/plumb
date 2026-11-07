//! SimAntics trees to Sima, level 1 (`docs/sima-design.md`, "Decompiler"): structured control
//! flow over the core language of `docs/sima-reference.md`, with operands as intrinsics and raw
//! slots.
//!
//! The steps: the node IR with each node's live edges; a graph whose vertices are statements
//! or branches, with short-circuit conditions joined and short exit tails copied; code placed
//! by the dominator tree ([`structure`]); jumps resolved to fall-through, `break`, `continue`
//! or `goto` ([`render`]); and rewrites to early exits and `while` ([`simplify`]).

mod calls;
mod chance;
mod check;
mod copies;
pub mod env;
pub use env::{OwnerEnv, Results};
mod fors;
mod graph;
mod lets;
mod matches;
mod node;
mod render;
mod results;
mod simplify;
mod steps;
mod structure;
pub mod types;
pub use types::{Annotations, Conflict};
mod vars;
mod wrappers;

use sima::parse::MAX_NESTING;
use std::sync::Arc;

use plumb_resources::bhav::Bhav;
use sima::ast::{self, Block, Function, Header, Marks, NodeExpr, Stmt, StmtKind};
use sima::library::TreeDecl;
use simantics_asm::Context;

use simantics_asm::symbols::{Scope, identifier};
use simantics_ir::dataflow::CallSummary;
use simantics_ir::{Effects, Op, Tree, effects};

use graph::{Graph, Kind};
use node::{Form, Nodes};
use structure::PLACEMENTS;

/// What the decompiler knows of the program around a tree.
pub trait Env {
    /// Names for data, trees, constants and strings.
    fn context(&self) -> Context<'_>;
    /// The parameter count of the tree a call reaches, when known.
    fn callee_args(&self, _tree: u16) -> Option<u8> {
        None
    }
    /// The function name a call uses, when the callee has one.
    fn callee_name(&self, _tree: u16) -> Option<String> {
        None
    }
    /// Whether the tree a call reaches can yield, when known.
    fn callee_yields(&self, _tree: u16) -> Option<bool> {
        None
    }
    /// What the tree a call reaches does to the caller's temps, when known; without it a call
    /// reads and may write every temp.
    fn callee_summary(&self, _tree: u16) -> Option<CallSummary> {
        None
    }
    /// The temps, as a mask, that the tree a call of this ID reaches writes on every path that
    /// returns true and that its callers read after it does: its results. The decompiled tree
    /// asks this of its own ID.
    fn result_temps(&self, _tree: u16) -> Option<u8> {
        None
    }
    /// The library's declaration of the tree a call of this ID reaches: `Ok` where it
    /// describes the tree, which the decompiled tree then follows, and otherwise why not. The
    /// decompiled tree asks this of its own ID too.
    fn declaration(&self, _tree: u16) -> Option<Result<Arc<TreeDecl>, String>> {
        None
    }
    /// The types the library declares, whose interfaces' methods Run Tree by Name nodes call.
    fn types(&self) -> Option<&sima::types::Types> {
        None
    }
    /// The library's `#[inline]` wrappers whose names no tree has, which nodes are recognised
    /// as calls of.
    fn wrappers(&self) -> Vec<Arc<sima::wrapper::Wrapper>> {
        Vec::new()
    }
}

/// Measurements of one decompiled tree.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub nodes: usize,
    pub unreachable: usize,
    /// Node copies made for duplicated tails.
    pub copies: usize,
    pub gotos: usize,
    /// Labelled `break`s and `continue`s of loops.
    pub labelled: usize,
    /// `break`s out of blocks.
    pub block_breaks: usize,
    /// Gotos into irreducible regions, out of loops, and forward.
    pub goto_kinds: [usize; 3],
    /// Gotos by the nodes their target dominates: 1, 2–3, 4–7, 8–15, more.
    pub goto_sizes: [usize; 5],
    /// Gotos whose target dominates an anchored node, which can't be copied.
    pub anchored_gotos: usize,
    pub anchors: usize,
    pub switch: bool,
    /// A tree without nodes, which the core has no form for.
    pub empty: bool,
    /// `match` statements.
    pub matches: usize,
    /// `for` loops over objects.
    pub fors: usize,
    /// Whether the function returns results in temps.
    pub results: bool,
    /// Calls whose results go to new variables.
    pub let_calls: usize,
    /// Copies of the stack object or a parameter read as the original.
    pub propagated: usize,
    /// Stores into locals nothing reads, left out.
    pub dead_stores: usize,
    /// Primitives whose output is the left side of an assignment, `x = prim(…)`.
    pub assigned_prims: usize,
    /// `chance(p%)` tests.
    pub chances: usize,
    /// `x.inc_lt(y)` and `x.dec_gt(y)` split into a step and a comparison.
    pub steps: usize,
    /// Nodes read as calls of `#[inline]` wrappers.
    pub wrappers: usize,
}

pub struct Decompiled {
    pub function: Function,
    pub stats: Stats,
    /// Nodes unreachable from node 0, which the function leaves out.
    pub dropped: Vec<u16>,
    /// Stores into locals nothing reads, which the function leaves out.
    pub dead: Vec<u16>,
    /// Nodes that keep their index (`@n`).
    pub anchors: Vec<u16>,
    /// Calls of trees the environment knows nothing of.
    pub unresolved: Vec<Unresolved>,
    /// The variable each temp and local holds at each node, for
    /// [`sima::print::Extras::webs`].
    pub webs: vars::Webs,
    /// Whether the function, lowered again, runs the tree's nodes edge for edge; the error says
    /// where it doesn't.
    pub check: Result<(), String>,
    /// The library's declarations of the tree and the trees it calls, by ID: followed, or why
    /// not.
    pub declarations: Vec<(u16, Result<Arc<TreeDecl>, String>)>,
    /// Variables whose types disagree, left untyped.
    pub type_conflicts: Vec<Conflict>,
}

/// A call the environment can't resolve: no parameter count for its tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unresolved {
    pub node: u16,
    pub tree: u16,
    pub scope: Option<Scope>,
}

/// A tree with what the decompiler needs to know of each node.
struct Prepared {
    tree: Tree,
    fx: Vec<Effects>,
    /// Nodes that can yield: `await`.
    yields: Vec<bool>,
    /// Nodes that keep their index: `@n`.
    anchors: Vec<bool>,
}

impl Prepared {
    fn new(bhav: &Bhav, env: &dyn Env) -> Self {
        let tree = Tree::from_bhav(bhav);
        let fx: Vec<Effects> = tree
            .nodes
            .iter()
            .map(|n| {
                let args = match n.op {
                    Op::Call { tree, .. } => env.callee_args(tree),
                    _ => None,
                };
                effects(n, args)
            })
            .collect();
        let callable: Vec<bool> = tree.nodes.iter().map(|n| !matches!(n.op, Op::Expr(_))).collect();
        let yields: Vec<bool> = fx
            .iter()
            .zip(&callable)
            .map(|(e, &c)| c && e.push.yields(e.yields, |id| env.callee_yields(id)).unwrap_or(true))
            .collect();
        // Stop points keep their indices; so does every node a switch tree can start at.
        let switch = bhav.tree_type == 4;
        let anchors = yields.iter().zip(&callable).map(|(&y, &c)| y || switch && c).collect();
        Self {
            tree,
            fx,
            yields,
            anchors,
        }
    }

    fn marks(&self, n: u32) -> Marks {
        Marks {
            anchor: self.anchors[n as usize].then_some(n),
            awaits: self.yields[n as usize],
        }
    }
}

/// Decompiles the tree `instance`, as far as the decompiler goes.
pub fn decompile(instance: u16, bhav: &Bhav, env: &dyn Env) -> Decompiled {
    decompile_level(instance, bhav, env, 2)
}

/// Decompiles the tree `instance` to `level` (`docs/sima-design.md`, "Decompiler"): 1 is
/// structured code over raw slots, 2 adds variables.
pub fn decompile_level(instance: u16, bhav: &Bhav, env: &dyn Env, level: u8) -> Decompiled {
    decompile_annotated(instance, bhav, env, level, &Annotations::default())
}

/// [`decompile_level`], with what annotations say about the tree's variables.
pub fn decompile_annotated(
    instance: u16,
    bhav: &Bhav,
    env: &dyn Env,
    level: u8,
    annotations: &Annotations,
) -> Decompiled {
    let prepared = Prepared::new(bhav, env);
    let Prepared { tree, fx, anchors, .. } = &prepared;
    let switch = bhav.tree_type == 4;
    let mut stats = Stats {
        nodes: tree.nodes.len(),
        anchors: anchors.iter().filter(|&&a| a).count(),
        switch,
        ..Stats::default()
    };
    let nodes = Nodes {
        bhav,
        env,
        own_scope: Scope::of_tree(instance as u32),
    };
    let marks = |n: u32| prepared.marks(n);
    let expr = |n: u32| match nodes.form(n, &tree.nodes[n as usize], marks(n)) {
        Form::Expr(e) => e,
        Form::Assign(_) => unreachable!("assignments are statements"),
    };
    let mut dropped = Vec::new();
    // Code nested deeper than Sima reads back is left as an error statement, and the tree
    // isn't structured at all: structuring it would take time and stack that grow with depth.
    let nesting = simantics_ir::cfg::nesting(&simantics_ir::cfg::Graph::live(tree, fx), 0, MAX_NESTING);
    let too_deep = nesting > MAX_NESTING;
    let body = if tree.nodes.is_empty() || too_deep {
        stats.empty = !too_deep;
        Block::new(vec![Stmt::new(StmtKind::Error)])
    } else {
        let stmt = |g: &Graph, v: u32| {
            let Kind::Stmt(kind, n) = g.v[v as usize].kind else {
                unreachable!("a statement vertex")
            };
            match (kind, nodes.form(n, &tree.nodes[n as usize], marks(n))) {
                (_, Form::Assign(a)) => StmtKind::Assign(a),
                (graph::Stmt::Assert { negated }, Form::Expr(e)) => {
                    let c = ast::Cond::Node(e);
                    StmtKind::Assert(if negated { c.negate() } else { c })
                }
                (k, Form::Expr(e)) => StmtKind::Eval(
                    e,
                    match k {
                        graph::Stmt::Try => ast::OnFalse::Return,
                        graph::Stmt::Ignore => ast::OnFalse::Ignore,
                        _ => ast::OnFalse::Error,
                    },
                ),
            }
        };
        let cond = |g: &Graph, v: u32| {
            let Kind::Branch(c) = &g.v[v as usize].kind else {
                unreachable!("a branch vertex")
            };
            to_cond(c, &expr)
        };
        let shape = |g: &Graph| {
            let stmt = |v| stmt(g, v);
            let cond = |v| cond(g, v);
            let mut best: Option<Shape> = None;
            for p in PLACEMENTS {
                let code = structure::structure(g, p);
                let mut r = render::Render::new(g, &stmt, &cond);
                let stmts = r.render(&code);
                if best
                    .as_ref()
                    .is_none_or(|b| r.gotos + r.labelled + r.block_breaks < b.jumps())
                {
                    best = Some(Shape {
                        stmts,
                        gotos: r.gotos,
                        labelled: r.labelled,
                        block_breaks: r.block_breaks,
                        targets: r.targets,
                    });
                }
            }
            best.unwrap()
        };
        let mut g = Graph::new(tree, fx, anchors);
        stats.unreachable = g.dropped.len();
        dropped.clone_from(&g.dropped);
        let mut best = shape(&g);
        // Copying a small merge into its predecessors can save jumps around it.
        if best.jumps() > 0 {
            for y in g.small_merges(anchors) {
                let mut h = g.clone();
                h.split(y);
                let s = shape(&h);
                if s.jumps() < best.jumps() {
                    (g, best) = (h, s);
                    if best.jumps() == 0 {
                        break;
                    }
                }
            }
        }
        stats.copies = g.copies;
        let Shape {
            stmts,
            gotos,
            labelled,
            block_breaks,
            targets,
        } = best;
        goto_stats(&g, anchors, &targets, &mut stats);
        stats.gotos = gotos;
        stats.labelled = labelled;
        stats.block_breaks = block_breaks;
        simplify::body(stmts)
    };
    let name_len = bhav
        .filename
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(bhav.filename.len());
    let name_bytes = &bhav.filename[..name_len];
    let declared = env.declaration(instance);
    let decl = declared.as_ref().and_then(|d| d.as_ref().ok()).cloned();
    let fn_name = match &decl {
        Some(d) => d.name.clone(),
        None => function_name(&String::from_utf8_lossy(name_bytes)).unwrap_or_else(|| format!("bhav_{instance:04x}")),
    };
    let mut body = body;
    let me = uses_me(&mut body);
    let function = Function {
        comments: Default::default(),
        header: Header {
            id: Some(instance),
            name: (name_bytes != fn_name.as_bytes()).then(|| name_bytes.to_vec()),
            locals: bhav.local_count,
            tree_type: bhav.tree_type,
            tree_version: bhav.tree_version,
            header_flag: bhav.header_flag,
            cache_flags: bhav.cache_flags.unwrap_or(0),
        },
        name: fn_name,
        me: me || decl.as_ref().is_some_and(|d| d.me.is_some()),
        params: match &decl {
            Some(d) => d.params.iter().map(|p| p.name.clone()).collect(),
            None => vec![None; bhav.arg_count as usize],
        },
        param_types: match &decl {
            Some(d) => d.params.iter().map(|p| p.ty.clone().stored()).collect(),
            None => vec![None; bhav.arg_count as usize],
        },
        me_type: decl.as_ref().and_then(|d| d.me.clone().flatten()),
        vars: Vec::new(),
        results: None,
        body,
    };
    let check = match too_deep {
        true => Err(format!("the tree nests more than {MAX_NESTING} levels deep")),
        false => check_prepared(&function, &prepared, &nodes),
    };
    let mut function = function;
    let mut dead = Vec::new();
    if level >= 2 && check.is_ok() {
        dead = lets::drop_dead_stores(&mut function, tree, fx);
        stats.dead_stores = dead.len();
        let copied = copies::propagate(&mut function, tree, fx);
        stats.propagated = copied.len();
        dead.extend(copied);
        stats.steps = steps::introduce(&mut function);
        dead.sort_unstable();
        let temps = match &decl {
            Some(d) => Some(d.result_mask()),
            None => env.result_temps(instance),
        };
        if let Some(temps) = temps {
            stats.results = results::introduce(&mut function, temps);
        }
        if let (Some(r), Some(d)) = (&mut function.results, decl.as_ref().and_then(|d| d.results.as_ref())) {
            r.option |= d.option;
            if d.types.len() == r.types.len() {
                r.types = d.types.iter().cloned().map(ast::Type::stored).collect();
            }
        }
        lets::introduce(&mut function, tree, fx, &prepared.yields);
        stats.chances = chance::introduce(&mut function, tree, fx, env);
        stats.let_calls = calls::introduce(&mut function, env);
        stats.matches = matches::introduce(&mut function.body);
        stats.fors = fors::introduce(&mut function.body, tree, fx);
    }
    lets::avoid_params(&mut function);
    stats.assigned_prims = assigned_prims(&function.body);
    let results = function
        .results
        .as_ref()
        .map_or(0, |r| r.temps.iter().fold(0, |m, &t| m | 1 << t));
    let webs = match too_deep {
        true => vars::Webs::default(),
        false => vars::webs(tree, fx, env, results),
    };
    let type_conflicts = if level >= 2 && check.is_ok() {
        types::introduce(&mut function, annotations, &webs, env)
    } else {
        Vec::new()
    };
    if level >= 2 && check.is_ok() {
        stats.wrappers = wrappers::introduce(&mut function, env);
    }
    let mut live = vec![true; tree.nodes.len()];
    for &d in &dropped {
        live[d as usize] = false;
    }
    let unresolved = (0..tree.nodes.len())
        .filter(|&i| live[i])
        .filter_map(|i| match tree.nodes[i].op {
            Op::Call { tree, .. } if env.callee_args(tree).is_none() => Some(Unresolved {
                node: i as u16,
                tree,
                scope: Scope::of_tree(tree as u32),
            }),
            _ => None,
        })
        .collect();
    Decompiled {
        function,
        stats,
        dropped,
        dead,
        anchors: (0..anchors.len())
            .filter(|&i| anchors[i] && live[i])
            .map(|i| i as u16)
            .collect(),
        unresolved,
        webs,
        check,
        declarations: declarations(instance, declared, tree, env),
        type_conflicts,
    }
}

/// The declarations of the tree and of each tree it calls.
fn declarations(
    instance: u16,
    own: Option<Result<Arc<TreeDecl>, String>>,
    tree: &Tree,
    env: &dyn Env,
) -> Vec<(u16, Result<Arc<TreeDecl>, String>)> {
    let mut ids: Vec<u16> = tree
        .nodes
        .iter()
        .filter_map(|n| match n.op {
            Op::Call { tree, .. } if tree != instance => Some(tree),
            _ => None,
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    own.map(|d| (instance, d))
        .into_iter()
        .chain(ids.into_iter().filter_map(|t| Some((t, env.declaration(t)?))))
        .collect()
}

/// Checks that `function`, lowered by the reference's rules, runs the nodes of the tree
/// `instance` edge for edge, as its decompilation does. The error says where they differ.
pub fn check(function: &Function, instance: u16, bhav: &Bhav, env: &dyn Env) -> Result<(), String> {
    let nodes = Nodes {
        bhav,
        env,
        own_scope: Scope::of_tree(instance as u32),
    };
    check_prepared(function, &Prepared::new(bhav, env), &nodes)
}

fn check_prepared(function: &Function, p: &Prepared, nodes: &Nodes) -> Result<(), String> {
    let check_nodes: Vec<check::Node> = p
        .tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (t, f) = graph::live(&p.fx[i]);
            check::Node {
                form: match nodes.form(i as u32, n, p.marks(i as u32)) {
                    Form::Assign(a) => check::Form::Assign(a),
                    Form::Expr(e) => check::Form::Expr(e),
                },
                on_true: t.then(|| graph::To::of(n.on_true)),
                on_false: f.then(|| graph::To::of(n.on_false)),
            }
        })
        .collect();
    check::check(function, &check_nodes)
}

/// Structured statements and the jumps they need.
/// The statements `x = prim(…);` and `let x = prim(…);` in `b`.
fn assigned_prims(b: &Block) -> usize {
    b.stmts
        .iter()
        .map(|s| {
            let own = match &s.kind {
                StmtKind::LetPrim(..) => 1,
                StmtKind::Eval(ast::NodeExpr::Intrinsic(i), _) => usize::from(i.out.is_some()),
                _ => 0,
            };
            own + s.kind.blocks().into_iter().map(assigned_prims).sum::<usize>()
        })
        .sum()
}

struct Shape {
    stmts: Vec<Stmt>,
    gotos: usize,
    labelled: usize,
    block_breaks: usize,
    targets: Vec<(u32, render::Jump)>,
}

/// Classifies the gotos to `targets` into `stats`.
fn goto_stats(g: &Graph, anchors: &[bool], targets: &[(u32, render::Jump)], stats: &mut Stats) {
    if targets.is_empty() {
        return;
    }
    let dom = simantics_ir::cfg::dominators(&g.cfg(), 0);
    for &(y, kind) in targets {
        stats.goto_kinds[kind as usize] += 1;
        let mut nodes = 0;
        let mut anchored = false;
        for &v in &dom.order {
            if dom.dominates(y, v) {
                let ns = g.v[v as usize].nodes();
                nodes += ns.len();
                anchored |= ns.iter().any(|&n| anchors[n as usize]);
            }
        }
        let bucket = match nodes {
            0..=1 => 0,
            2..=3 => 1,
            4..=7 => 2,
            8..=15 => 3,
            _ => 4,
        };
        stats.goto_sizes[bucket] += 1;
        stats.anchored_gotos += usize::from(anchored);
    }
}

impl Shape {
    fn jumps(&self) -> usize {
        self.gotos + self.labelled + self.block_breaks
    }
}

/// Sima's keywords, which a generated name must avoid.
const KEYWORDS: &[&str] = &[
    "as",
    "assert",
    "await",
    "break",
    "const",
    "continue",
    "defer",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "goto",
    "if",
    "impl",
    "in",
    "interaction",
    "interface",
    "let",
    "loop",
    "match",
    "me",
    "mod",
    "mut",
    "object",
    "pub",
    "return",
    "self",
    "semiglobal",
    "static",
    "struct",
    "table",
    "test",
    "true",
    "type",
    "use",
    "where",
    "while",
    "wrap",
];

/// Whether code reads or writes Me's data.
fn uses_me(body: &mut Block) -> bool {
    let mut me = false;
    body.visit_places(&mut |_, p| {
        if let ast::Place::Ref(r) = p {
            me |= node::is_me(r);
        }
    });
    me
}

/// A function name for a tree name, if it makes one.
pub fn function_name(name: &str) -> Option<String> {
    identifier(name).filter(|n| !KEYWORDS.contains(&n.as_str()))
}

fn to_cond(c: &graph::Cond, expr: &dyn Fn(u32) -> NodeExpr) -> ast::Cond {
    match c {
        graph::Cond::Leaf(n) => ast::Cond::Node(expr(*n)),
        graph::Cond::Not(c) => to_cond(c, expr).negate(),
        graph::Cond::And(a, b) => ast::Cond::and(vec![to_cond(a, expr), to_cond(b, expr)]),
        graph::Cond::Or(a, b) => ast::Cond::or(vec![to_cond(a, expr), to_cond(b, expr)]),
    }
}
