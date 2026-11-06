//! The decompiler's view of a program in a set of resources, for one owner: the object whose
//! tree table a tree's calls resolve against. The CLI, the surveys and the daemon all decompile
//! through it, so they print the same Sima for the same tree.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use plumb_core::{GLOBAL_GROUP, ResourceKey, TypeId};
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::dataflow::CallSummary;
use simantics_ir::semantics::Push;
use simantics_ir::summary::{self, Summary};
use simantics_ir::{Op, Tree, effects};

use crate::{Env, function_name};

/// More trees than this in a call graph leave a call's summary unknown.
const SUMMARY_TREES: usize = 2000;

/// What a tree's calls reach when the object in `object` runs it: global trees from the global
/// group, semi-global ones from `semiglobal`, private ones from `object`. Without an object,
/// private calls stay unresolved.
pub struct OwnerEnv<'a> {
    resources: &'a dyn Resources,
    names: Symbols,
    frame: Frame,
    object: Option<u32>,
    semiglobal: Option<u32>,
    yields: RefCell<HashMap<u16, Option<bool>>>,
    /// What each reached tree does, from its call graph; `None` when unknown.
    summaries: RefCell<HashMap<u16, Option<Summary>>>,
    results: OnceCell<Arc<Results>>,
}

impl<'a> OwnerEnv<'a> {
    /// With `names` for the code, and the object and semi-global groups calls resolve in.
    pub fn new(resources: &'a dyn Resources, names: Symbols, object: Option<u32>, semiglobal: Option<u32>) -> Self {
        Self {
            resources,
            names,
            frame: Frame::new(),
            object,
            semiglobal,
            yields: RefCell::new(HashMap::new()),
            summaries: RefCell::new(HashMap::new()),
            results: OnceCell::new(),
        }
    }

    /// For the tree `instance` in `group`, as its own group runs it: a private tree's object
    /// is its group, and the semi-global group comes from `symbols`. A semi-global tree has no
    /// object, so its private calls stay unresolved.
    pub fn for_tree(resources: &'a dyn Resources, symbols: &PackageSymbols, group: u32, instance: u32) -> Self {
        let (object, semiglobal) = tables(group, instance, &|g| symbols.semiglobal_of(g));
        Self::new(resources, symbols.for_tree(group, instance), object, semiglobal)
    }

    /// With the results of every tree known, such as [`Results::new`] over a whole package;
    /// otherwise they come from the callers in the owner's groups and the global group.
    pub fn with_results(self, results: Arc<Results>) -> Self {
        let _ = self.results.set(results);
        self
    }

    /// The names the code is printed and parsed with.
    pub fn names(&self) -> &Symbols {
        &self.names
    }

    /// The object whose private trees calls reach, if known.
    pub fn object(&self) -> Option<u32> {
        self.object
    }

    /// The group a call of `tree` runs a tree from.
    pub fn group_of(&self, tree: u16) -> Option<u32> {
        match Scope::of_tree(tree as u32)? {
            Scope::Global => Some(GLOBAL_GROUP),
            Scope::Semiglobal => self.semiglobal,
            Scope::Private => self.object,
        }
    }

    /// The tree a call of `tree` runs.
    pub fn callee(&self, tree: u16) -> Option<Bhav> {
        let group = self.group_of(tree)?;
        Bhav::parse(&self.resources.get(&bhav_key(group, tree))?).ok()
    }

    /// Whether a tree can yield: one of its nodes yields, or a call or push that may.
    pub fn tree_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields_with(tree, &|t| self.tree_yields(t))
    }

    /// [`Self::tree_yields`], with `nested` answering for the trees it calls.
    pub fn tree_yields_with(&self, tree: u16, nested: &dyn Fn(u16) -> Option<bool>) -> Option<bool> {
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
                    Push::Tree(id) => nested(id).unwrap_or(true),
                    Push::NamedSync => false,
                    _ => true,
                }
            })
        });
        self.yields.borrow_mut().insert(tree, result);
        result
    }

    /// What running `tree` does, from the summaries of every tree it reaches; those are kept
    /// too.
    pub fn summary(&self, tree: u16) -> Option<Summary> {
        if let Some(known) = self.summaries.borrow().get(&tree) {
            return known.clone();
        }
        let found = summary::reachable(tree, &|t| self.callee(t), &|t| self.callee_args(t), SUMMARY_TREES);
        let mut memo = self.summaries.borrow_mut();
        match found {
            Some(all) => {
                for (t, s) in all {
                    memo.entry(t).or_insert(s);
                }
            }
            None => {
                memo.insert(tree, None);
            }
        }
        memo.get(&tree).cloned().flatten()
    }
}

impl Env for OwnerEnv<'_> {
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
        self.callee(tree)?;
        self.names
            .tree_identifier(tree)
            .filter(|id| function_name(id).as_deref() == Some(id.as_str()))
    }

    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields(tree)
    }

    fn callee_summary(&self, tree: u16) -> Option<CallSummary> {
        self.summary(tree).map(|s| s.call())
    }

    fn result_temps(&self, tree: u16) -> Option<u8> {
        let group = self.group_of(tree)?;
        let results = self.results.get_or_init(|| {
            let mut groups = vec![GLOBAL_GROUP];
            groups.extend(self.object);
            groups.extend(self.semiglobal);
            let (object, semiglobal) = (self.object, self.semiglobal);
            let semiglobal_of = move |g: u32| if Some(g) == object { semiglobal } else { None };
            Arc::new(Results::new(self.resources, Some(&groups), &semiglobal_of))
        });
        Some(results.get(group, tree))
    }
}

/// The object and semi-global groups the calls of tree `instance` in `group` resolve in, as its
/// own group runs it.
fn tables(group: u32, instance: u32, semiglobal_of: &dyn Fn(u32) -> Option<u32>) -> (Option<u32>, Option<u32>) {
    match Scope::of_tree(instance) {
        Some(Scope::Global) => (None, None),
        Some(Scope::Semiglobal) => (None, Some(semiglobal_of(group).unwrap_or(group))),
        _ => (Some(group), semiglobal_of(group)),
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
    /// Over the BHAVs of `resources` in `groups`, or all of them, each running as its own group
    /// does; `semiglobal_of` gives an object group's semi-global group.
    pub fn new(resources: &dyn Resources, groups: Option<&[u32]>, semiglobal_of: &dyn Fn(u32) -> Option<u32>) -> Self {
        let bhavs: Vec<(ResourceKey, Bhav)> = resources
            .keys()
            .into_iter()
            .filter(|k| k.type_id == TypeId::BHAV && groups.is_none_or(|g| g.contains(&k.group)))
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
            let (object, semiglobal) = tables(k.group, k.instance, semiglobal_of);
            let unit = |id: u16| {
                let g = match Scope::of_tree(id as u32)? {
                    Scope::Global => GLOBAL_GROUP,
                    Scope::Semiglobal => semiglobal?,
                    Scope::Private => object?,
                };
                at.get(&(g, id)).copied()
            };
            let fx: Vec<_> = tree
                .nodes
                .iter()
                .map(|n| {
                    let args = match n.op {
                        Op::Call { tree, .. } => unit(tree).map(|u| bhavs[u].1.arg_count),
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

    /// The results mask of tree `tree` in `group`.
    pub fn get(&self, group: u32, tree: u16) -> u8 {
        self.0.get(&(group, tree)).copied().unwrap_or(0)
    }
}
