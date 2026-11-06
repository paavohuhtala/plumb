//! Sima for the CLI: decompiling trees in the context of a set of resources.

use std::cell::RefCell;
use std::collections::HashMap;

use plumb_core::{ResourceKey, TypeId};
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima::print::Printed;
use sima_decompile::{Decompiled, Env, function_name};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::dataflow::CallSummary;
use simantics_ir::semantics::Push;
use simantics_ir::{Effects, Tree, Unit, effects, summarize};

/// Trees a summary may take in: a call graph larger than this leaves the call unknown.
const SUMMARY_TREES: usize = 2000;

/// The global group, whose trees every object's tree table holds.
const GLOBAL_GROUP: u32 = 0x7FD46CD0;

/// A tree's surroundings in a set of resources: names, and the trees its calls reach. Calls
/// resolve as the running object's tree table would: global trees from the global group,
/// semi-global ones from the semi-global group, private ones from the object's group, which is
/// known only when the tree itself is private.
pub struct ViewEnv<'a> {
    resources: &'a dyn Resources,
    names: Symbols,
    frame: Frame,
    object: Option<u32>,
    semiglobal: Option<u32>,
    yields: RefCell<HashMap<u16, Option<bool>>>,
    summaries: RefCell<HashMap<u16, Option<CallSummary>>>,
}

impl<'a> ViewEnv<'a> {
    pub fn new(resources: &'a dyn Resources, symbols: &PackageSymbols, group: u32, instance: u32) -> Self {
        let (object, semiglobal) = match Scope::of_tree(instance) {
            Some(Scope::Global) => (None, None),
            Some(Scope::Semiglobal) => (None, Some(symbols.semiglobal_of(group).unwrap_or(group))),
            _ => (Some(group), symbols.semiglobal_of(group)),
        };
        Self {
            resources,
            names: symbols.for_tree(group, instance),
            // Level 1 writes raw slots; the signature declares no names.
            frame: Frame::new(),
            object,
            semiglobal,
            yields: RefCell::new(HashMap::new()),
            summaries: RefCell::new(HashMap::new()),
        }
    }

    fn callee(&self, tree: u16) -> Option<Bhav> {
        let group = match Scope::of_tree(tree as u32)? {
            Scope::Global => GLOBAL_GROUP,
            Scope::Semiglobal => self.semiglobal?,
            Scope::Private => self.object?,
        };
        let key = ResourceKey {
            type_id: TypeId::BHAV,
            group,
            instance: tree as u32,
            resource: 0,
        };
        Bhav::parse(&self.resources.get(&key)?).ok()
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
        // The trees `root` reaches, callees after their first caller.
        let mut ids = vec![root];
        let mut at: HashMap<u16, usize> = HashMap::from([(root, 0)]);
        let mut trees: Vec<Option<(Tree, Vec<Effects>)>> = Vec::new();
        while trees.len() < ids.len() {
            if ids.len() > SUMMARY_TREES {
                self.summaries.borrow_mut().insert(root, None);
                return None;
            }
            let id = ids[trees.len()];
            let unit = self.callee(id).map(|bhav| {
                let tree = Tree::from_bhav(&bhav);
                let fx: Vec<Effects> = tree
                    .nodes
                    .iter()
                    .map(|n| {
                        let args = match n.op {
                            simantics_ir::Op::Call { tree, .. } => self.callee_args(tree),
                            _ => None,
                        };
                        effects(n, args)
                    })
                    .collect();
                for e in &fx {
                    if let Push::Tree(c) = e.push
                        && !at.contains_key(&c)
                    {
                        at.insert(c, ids.len());
                        ids.push(c);
                    }
                }
                (tree, fx)
            });
            trees.push(unit);
        }
        let callees: Vec<Vec<Option<usize>>> = trees
            .iter()
            .map(|t| match t {
                Some((_, fx)) => fx
                    .iter()
                    .map(|e| match e.push {
                        Push::Tree(c) => at.get(&c).copied().filter(|&i| trees[i].is_some()),
                        _ => None,
                    })
                    .collect(),
                None => Vec::new(),
            })
            .collect();
        let units: Vec<Option<Unit>> = trees
            .iter()
            .zip(&callees)
            .map(|(t, callees)| t.as_ref().map(|(tree, effects)| Unit { tree, effects, callees }))
            .collect();
        let summaries = summarize(&units);
        let mut memo = self.summaries.borrow_mut();
        for (i, &id) in ids.iter().enumerate() {
            memo.entry(id)
                .or_insert(trees[i].is_some().then(|| summaries[i].call()));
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
}

/// Decompiles a BHAV in its surroundings and prints it.
pub fn decompile(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
) -> (Printed, Decompiled) {
    let (text, d, _) = decompile_checked(resources, symbols, key, bhav, false);
    (text, d)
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
) -> (Printed, Decompiled, Checks) {
    let env = ViewEnv::new(resources, symbols, key.group, key.instance);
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
            let mut spans: Vec<(u32, u32)> = f.origins().iter().filter_map(|o| o.span).collect();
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
                if c.spans
                    .iter()
                    .any(|s| printed_spans.binary_search(&(s.start, s.end)).is_err())
                {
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
