//! Sima for the CLI: decompiling trees in the context of a set of resources.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use plumb_core::{ResourceKey, TypeId};
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima::print::Printed;
use sima_decompile::{Decompiled, Env, function_name};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::dataflow::CallSummary;
use simantics_ir::semantics::Push;
use simantics_ir::{Tree, effects, summary};

/// Trees a summary may take in: a call graph larger than this leaves the call unknown.
const SUMMARY_TREES: usize = 2000;

/// The global group, whose trees every object's tree table holds.
use plumb_core::GLOBAL_GROUP;

/// A tree's surroundings in a set of resources: names, and the trees its calls reach. Calls
/// resolve as the running object's tree table would: global trees from the global group,
/// semi-global ones from the semi-global group, private ones from the object's group, which is
/// known only when the tree itself is private.
pub struct ViewEnv<'a> {
    resources: &'a dyn Resources,
    symbols: &'a PackageSymbols<'a>,
    names: Symbols,
    frame: Frame,
    group: u32,
    tables: Tables,
    yields: RefCell<HashMap<u16, Option<bool>>>,
    summaries: RefCell<HashMap<u16, Option<CallSummary>>>,
    results: OnceCell<Rc<Results>>,
}

/// The groups a tree's calls resolve in: the object's own, known only when the tree is
/// private, and the semi-global one.
#[derive(Clone, Copy)]
struct Tables {
    object: Option<u32>,
    semiglobal: Option<u32>,
}

impl Tables {
    fn of(symbols: &PackageSymbols, group: u32, instance: u32) -> Self {
        let (object, semiglobal) = match Scope::of_tree(instance) {
            Some(Scope::Global) => (None, None),
            Some(Scope::Semiglobal) => (None, Some(symbols.semiglobal_of(group).unwrap_or(group))),
            _ => (Some(group), symbols.semiglobal_of(group)),
        };
        Self { object, semiglobal }
    }

    /// The group a call of `tree` runs a tree from.
    fn group(&self, tree: u16) -> Option<u32> {
        match Scope::of_tree(tree as u32)? {
            Scope::Global => Some(GLOBAL_GROUP),
            Scope::Semiglobal => self.semiglobal,
            Scope::Private => self.object,
        }
    }
}

fn bhav_key(group: u32, tree: u16) -> ResourceKey {
    ResourceKey {
        type_id: TypeId::BHAV,
        group,
        instance: tree as u32,
        resource: 0,
    }
}

/// The results of trees ([`summary::results`]), by group and ID, as far as the callers among
/// some set of trees show them.
pub struct Results(HashMap<(u32, u16), u8>);

impl Results {
    /// Over the BHAVs of `resources` in `groups`, or all of them.
    pub fn new(resources: &dyn Resources, symbols: &PackageSymbols, groups: Option<&[u32]>) -> Self {
        let keys: Vec<ResourceKey> = resources
            .keys()
            .into_iter()
            .filter(|k| k.type_id == TypeId::BHAV && groups.is_none_or(|g| g.contains(&k.group)))
            .collect();
        let bhavs: Vec<(ResourceKey, Bhav)> = keys
            .into_iter()
            .filter_map(|k| Some((k, Bhav::parse(&resources.get(&k)?).ok()?)))
            .collect();
        let at: HashMap<(u32, u16), usize> = bhavs
            .iter()
            .enumerate()
            .map(|(i, (k, _))| ((k.group, k.instance as u16), i))
            .collect();
        let trees: Vec<Tree> = bhavs.iter().map(|(_, b)| Tree::from_bhav(b)).collect();
        let mut fxs = Vec::with_capacity(trees.len());
        let mut callees = Vec::with_capacity(trees.len());
        for ((k, _), tree) in bhavs.iter().zip(&trees) {
            let tables = Tables::of(symbols, k.group, k.instance);
            let unit = |id: u16| tables.group(id).and_then(|g| at.get(&(g, id)).copied());
            let fx: Vec<_> = tree
                .nodes
                .iter()
                .map(|n| {
                    let args = match n.op {
                        simantics_ir::Op::Call { tree, .. } => unit(tree).map(|u| bhavs[u].1.arg_count),
                        _ => None,
                    };
                    effects(n, args)
                })
                .collect();
            callees.push(
                fx.iter()
                    .map(|e| match e.push {
                        Push::Tree(id) => unit(id),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            );
            fxs.push(fx);
        }
        let units: Vec<Option<summary::Unit>> = trees
            .iter()
            .zip(&fxs)
            .zip(&callees)
            .map(|((tree, effects), callees)| Some(summary::Unit { tree, effects, callees }))
            .collect();
        let summaries = summary::summarize(&units);
        let results = summary::results(&units, &summaries);
        Self(
            bhavs
                .iter()
                .zip(results)
                .filter(|(_, r)| !r.is_empty())
                .map(|((k, _), r)| ((k.group, k.instance as u16), r.temp_mask()))
                .collect(),
        )
    }

    fn get(&self, group: u32, tree: u16) -> u8 {
        self.0.get(&(group, tree)).copied().unwrap_or(0)
    }
}

impl<'a> ViewEnv<'a> {
    pub fn new(resources: &'a dyn Resources, symbols: &'a PackageSymbols<'a>, group: u32, instance: u32) -> Self {
        Self {
            resources,
            symbols,
            names: symbols.for_tree(group, instance),
            // Level 1 writes raw slots; the signature declares no names.
            frame: Frame::new(),
            group,
            tables: Tables::of(symbols, group, instance),
            yields: RefCell::new(HashMap::new()),
            summaries: RefCell::new(HashMap::new()),
            results: OnceCell::new(),
        }
    }

    /// With the results of every tree, from callers in all of `resources`; otherwise they come
    /// from the callers in the tree's own group, its semi-global group and the global group.
    pub fn with_results(self, results: Rc<Results>) -> Self {
        let _ = self.results.set(results);
        self
    }

    fn callee(&self, tree: u16) -> Option<Bhav> {
        let group = self.tables.group(tree)?;
        Bhav::parse(&self.resources.get(&bhav_key(group, tree))?).ok()
    }

    /// Whether a tree can yield: one of its nodes yields, or a call or push that may.
    fn tree_yields(&self, tree: u16) -> Option<bool> {
        if let Some(&known) = self.yields.borrow().get(&tree) {
            return known;
        }
        // Recursion adds nothing a tree doesn't do itself.
        self.yields.borrow_mut().insert(tree, Some(false));
        let result = self.callee(tree).map(|bhav| {
            Tree::from_bhav(&bhav).nodes.iter().any(|n| {
                let e = effects(n, None);
                match e.push {
                    Push::None => e.yields,
                    Push::Tree(id) => self.tree_yields(id).unwrap_or(true),
                    Push::NamedSync => false,
                    _ => true,
                }
            })
        });
        self.yields.borrow_mut().insert(tree, result);
        result
    }
}

impl ViewEnv<'_> {
    /// The call summary of `root`, from the summaries of every tree it reaches; those are kept
    /// too.
    fn tree_summary(&self, root: u16) -> Option<CallSummary> {
        if let Some(&known) = self.summaries.borrow().get(&root) {
            return known;
        }
        let found = summary::reachable(root, &|t| self.callee(t), &|t| self.callee_args(t), SUMMARY_TREES);
        let mut memo = self.summaries.borrow_mut();
        match found {
            None => {
                memo.insert(root, None);
            }
            Some(all) => {
                for (id, s) in all {
                    memo.entry(id).or_insert(s.map(|s| s.call()));
                }
            }
        }
        memo[&root]
    }
}

impl Env for ViewEnv<'_> {
    fn context(&self) -> Context<'_> {
        Context {
            symbols: &self.names,
            frame: &self.frame,
        }
    }

    fn callee_args(&self, tree: u16) -> Option<u8> {
        self.callee(tree).map(|b| b.arg_count)
    }

    fn callee_name(&self, tree: u16) -> Option<String> {
        self.names
            .tree_identifier(tree)
            .filter(|id| function_name(id).as_deref() == Some(id.as_str()))
    }

    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields(tree)
    }

    fn callee_summary(&self, tree: u16) -> Option<CallSummary> {
        self.tree_summary(tree)
    }

    fn result_temps(&self, tree: u16) -> Option<u8> {
        let group = self.tables.group(tree)?;
        let results = self.results.get_or_init(|| {
            let mut groups = vec![self.group, GLOBAL_GROUP];
            groups.extend(self.tables.semiglobal);
            Rc::new(Results::new(self.resources, self.symbols, Some(&groups)))
        });
        Some(results.get(group, tree))
    }
}

/// Decompiles a BHAV to `level` and prints it.
pub fn decompile_level(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
    level: u8,
) -> Printed {
    let env = ViewEnv::new(resources, symbols, key.group, key.instance);
    let d = sima_decompile::decompile_level(key.instance as u16, bhav, &env, level);
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        ..Default::default()
    };
    sima::print::printed_with(&d.function, env.context(), &extras)
}

/// The round trip of a decompiled tree.
pub struct Checks {
    /// Whether the printed Sima parses back to the same function, comments aside, with each
    /// node expression where the printer put it.
    pub parse: Result<(), String>,
    /// Whether that compiles to a tree that does what the original does.
    pub compile: Result<(), String>,
    /// The compiled tree's node count.
    pub nodes: usize,
}

/// [`decompile`], and with `check` the round trip through the parser and the compiler.
pub fn decompile_checked(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
    check: bool,
    results: Option<Rc<Results>>,
) -> (Printed, Decompiled, Checks) {
    let mut env = ViewEnv::new(resources, symbols, key.group, key.instance);
    if let Some(r) = results {
        env = env.with_results(r);
    }
    let d = sima_decompile::decompile(key.instance as u16, bhav, &env);
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        ..Default::default()
    };
    let printed = sima::print::printed_with(&d.function, env.context(), &extras);
    let checks = if check {
        round_trip(&printed, &d, &env, bhav)
    } else {
        Checks {
            parse: Ok(()),
            compile: Ok(()),
            nodes: 0,
        }
    };
    (printed, d, checks)
}

/// Parses `printed`, the printed form of `d`, compiles it and compares the result with `bhav`.
pub fn round_trip(printed: &Printed, d: &Decompiled, env: &ViewEnv, bhav: &Bhav) -> Checks {
    let text = printed.text.as_str();
    let parsed = match sima::parse::parse(text, env.names.clone()) {
        Ok(p) => p,
        Err(e) => {
            return Checks {
                parse: Err(e.to_string()),
                compile: Err("doesn't parse".to_owned()),
                nodes: 0,
            };
        }
    };
    let printed_spans: Vec<(u32, u32)> = printed.spans.iter().map(|s| (s.start, s.end)).collect();
    let parse = match &parsed.functions[..] {
        [f] if *f == d.function => {
            // Expressions the decompiler made up, such as `let mut x = 0;`, have no node.
            let mut spans: Vec<(u32, u32)> = f
                .origins()
                .iter()
                .zip(d.function.origins())
                .filter(|(_, o)| o.node.is_some())
                .filter_map(|(o, _)| o.span)
                .collect();
            spans.sort();
            let show = |s: Option<&(u32, u32)>| {
                s.map_or("nothing".to_owned(), |&(a, b)| {
                    format!("`{}`", &text[a as usize..b as usize])
                })
            };
            match (0..spans.len().max(printed_spans.len())).find(|&i| spans.get(i) != printed_spans.get(i)) {
                None => Ok(()),
                Some(i) => Err(format!(
                    "the parser finds {} where the printer put {}",
                    show(spans.get(i)),
                    show(printed_spans.get(i))
                )),
            }
        }
        [f] => Err(first_difference(&sima::print::function(f, env.context()), text)),
        _ => Err(format!("{} functions", parsed.functions.len())),
    };
    let mut nodes = 0;
    let compile = match parsed.functions.first() {
        None => Err("no function".to_owned()),
        Some(f) => sima_compile::compile(f, &|n| env.names.tree_by_identifier(n))
            .map_err(|e| format!("compile: {}", e.message))
            .and_then(|c| {
                nodes = c.bhav.nodes.len();
                let mut exprs: Vec<(u32, u32)> = f.origins().iter().filter_map(|o| o.span).collect();
                exprs.sort();
                if c.spans.iter().any(|s| exprs.binary_search(&(s.start, s.end)).is_err()) {
                    return Err("a compiled node maps to no node expression".to_owned());
                }
                sima_compile::equiv::equivalent(bhav, &c.bhav, &|t| env.callee_args(t))
            }),
    };
    Checks { parse, compile, nodes }
}

/// The first line where two texts differ.
fn first_difference(a: &str, b: &str) -> String {
    match a.lines().zip(b.lines()).enumerate().find(|(_, (x, y))| x != y) {
        Some((i, (x, y))) => format!("line {}: `{}` parses as `{}`", i + 1, y.trim(), x.trim()),
        None => "the trees differ, the text doesn't".to_owned(),
    }
}
