//! The program in a set of resources ([`sima::program::Program`]), for one owner: the object
//! whose tree table a tree's calls resolve against. The CLI, the surveys, the daemon and the
//! language server decompile and compile through it, so they read the same facts for the same
//! tree.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use plumb_core::{GLOBAL_GROUP, ResourceKey, TypeId};
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima::ast::Type;
use sima::library::{Declarations, GroupRef, Location, ParamDecl, ResultsDecl, TreeDecl};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::dataflow::CallSummary;
use simantics_ir::semantics::Push;
use simantics_ir::summary::{self, Summary};
use simantics_ir::{Op, Tree, effects};

use sima::program::{Program, function_name};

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
    declarations: Option<Arc<Declarations>>,
    types: Option<Arc<sima::types::Types>>,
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
            declarations: None,
            types: None,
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

    /// With the library's declarations, which name trees and their parameters and give their
    /// results.
    pub fn with_declarations(mut self, declarations: Arc<Declarations>) -> Self {
        self.declarations = Some(declarations);
        self
    }

    /// With the library's types, whose interfaces' methods Run Tree by Name nodes call.
    pub fn with_types(mut self, types: Arc<sima::types::Types>) -> Self {
        self.types = Some(types);
        self
    }

    /// The library's declaration of the tree a call of `tree` runs, whether or not it matches
    /// the tree.
    /// The library's `#[inline]` wrapper named `name`.
    pub fn wrapper(&self, name: &str) -> Option<Arc<sima::wrapper::Wrapper>> {
        self.declarations.as_ref()?.wrapper(name).cloned()
    }

    pub fn declared(&self, tree: u16) -> Option<&Arc<TreeDecl>> {
        self.declarations.as_ref()?.tree(self.group_of(tree)?, tree)
    }

    /// The tree a function name stands for in calls: a declared name of a tree calls reach,
    /// or a tree name shortened to an identifier, when only one tree answers to it.
    pub fn tree_named(&self, name: &str) -> Option<u16> {
        let mut found = None;
        let declared = self.declarations.iter().flat_map(|d| d.named(name));
        let declared = declared.filter(|&&(g, t)| self.group_of(t) == Some(g)).map(|&(_, t)| t);
        for t in declared.chain(self.names.tree_by_identifier(name)) {
            match found {
                None => found = Some(t),
                Some(f) if f == t => {}
                Some(_) => return None,
            }
        }
        found
    }

    /// The generated binding of the tree a call of `tree` runs, as a declaration that this
    /// environment follows as it is: the tree's name as a function name (or `bhav_xxxx`),
    /// a `_: i16` per parameter, `me` where `uses_me` finds the tree uses Me's data (as
    /// `sima_decompile::tree_uses_me` does), the results callers read,
    /// as `Option` unless the tree never returns false, and `#[effects(!yield)]` where it can't
    /// yield, so an override that yields shows. Its location is empty.
    pub fn binding(&self, tree: u16, uses_me: &dyn Fn(u16, &Bhav) -> bool) -> Option<TreeDecl> {
        let bhav = self.callee(tree)?;
        let group = match Scope::of_tree(u32::from(tree))? {
            Scope::Global => GroupRef::Global,
            _ => GroupRef::Id(self.group_of(tree)?),
        };
        let name = self
            .names
            .tree_identifier(tree)
            .filter(|id| function_name(id).as_deref() == Some(id.as_str()) && self.tree_named(id) == Some(tree))
            .unwrap_or_else(|| format!("bhav_{tree:04x}"));
        let me = uses_me(tree, &bhav);
        let mask = self.result_temps(tree).unwrap_or(0);
        let temps: Vec<u16> = (0..8).filter(|k| mask & (1 << k) != 0).collect();
        let results = (!temps.is_empty()).then(|| ResultsDecl {
            types: vec![Type::i16(); temps.len()],
            temps,
            option: self.summary(tree).is_none_or(|s| s.can_false),
        });
        Some(TreeDecl {
            group,
            instance: tree,
            name,
            doc: None,
            me: me.then_some(None),
            receiver: false,
            params: (0..bhav.arg_count)
                .map(|_| ParamDecl {
                    name: None,
                    ty: Type::i16(),
                })
                .collect(),
            results,
            yields: (self.tree_yields(tree) == Some(false)).then_some(false),
            at: Location {
                path: Arc::from(std::path::Path::new("")),
                start: 0,
                end: 0,
                line: 0,
            },
        })
    }

    /// Why `decl` doesn't describe the tree `tree` runs, if it doesn't.
    fn mismatch(&self, tree: u16, decl: &TreeDecl) -> Option<String> {
        let bhav = self.callee(tree)?;
        let n = decl.params.len();
        if n != usize::from(bhav.arg_count) {
            return Some(format!(
                "it declares {n} parameters, and the tree takes {}",
                bhav.arg_count
            ));
        }
        if function_name(&decl.name).as_deref() != Some(decl.name.as_str()) {
            return Some(format!("`{}` is a keyword", decl.name));
        }
        if self.tree_named(&decl.name) != Some(tree) {
            return Some(format!("another tree is named `{}` too", decl.name));
        }
        for p in decl.params.iter().filter_map(|p| p.name.as_deref()) {
            let constant = Scope::ALL.iter().any(|&s| self.names.constant_in(s, p).is_some());
            if constant || function_name(p).as_deref() != Some(p) {
                return Some(format!("the parameter name `{p}` is a keyword or a constant table's"));
            }
        }
        if let Some(r) = &decl.results
            && let Some(s) = self.summary(tree)
        {
            let unwritten = r
                .temps
                .iter()
                .find(|&&t| !s.writes_on_true.contains(simantics_ir::Slot::Temp(t)));
            if let Some(t) = unwritten {
                return Some(format!(
                    "the tree doesn't write temp[{t}] on every path that returns true"
                ));
            }
            if !r.option && s.can_false {
                return Some("the tree can return false, which needs `Option`".to_owned());
            }
        }
        if decl.yields == Some(false) && self.tree_yields(tree) == Some(true) {
            return Some("the tree can yield, and it's declared `!yield`".to_owned());
        }
        None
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

    /// Whether a tree can yield: true if a node reachable from its first can, false if none
    /// can, and `None` if that turns on a tree not known: a missing callee, or the tree a
    /// dynamic push finds.
    pub fn tree_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields_with(tree, &|_| None)
    }

    /// [`Self::tree_yields`], with `answer` giving the answer for a callee it knows, which is
    /// then taken as it is; the env reads the others itself. The answers for every tree the
    /// query reaches are found together, as the least fixpoint from "doesn't yield" up through
    /// "unknown" to "yields", so trees calling each other get the same answer whichever is asked
    /// first. An env answers with one `answer` throughout.
    pub fn tree_yields_with(&self, tree: u16, answer: &dyn Fn(u16) -> Option<Option<bool>>) -> Option<bool> {
        if let Some(&known) = self.yields.borrow().get(&tree) {
            return known;
        }
        // The trees the query reaches that the env reads itself, with the pushes of their
        // reachable nodes; `None` for a tree that's missing.
        let mut trees: HashMap<u16, Option<Vec<(Push, bool)>>> = HashMap::new();
        let mut todo = vec![tree];
        while let Some(t) = todo.pop() {
            if trees.contains_key(&t) || self.yields.borrow().contains_key(&t) {
                continue;
            }
            let pushes = self.callee(t).map(|bhav| {
                let tree = Tree::from_bhav(&bhav);
                reachable(&tree)
                    .filter_map(|i| tree.nodes.get(i))
                    .map(|n| {
                        let e = effects(n, None);
                        (e.push, e.yields)
                    })
                    .collect::<Vec<_>>()
            });
            for (push, _) in pushes.iter().flatten() {
                if let Push::Tree(c) = *push
                    && answer(c).is_none()
                {
                    todo.push(c);
                }
            }
            trees.insert(t, pushes);
        }
        // Ordered false < unknown < true; each tree only goes up, so the iteration settles.
        let rank = |y: Option<bool>| match y {
            Some(false) => 0,
            None => 1,
            Some(true) => 2,
        };
        let mut found: HashMap<u16, Option<bool>> = trees
            .iter()
            .map(|(&t, p)| (t, if p.is_some() { Some(false) } else { None }))
            .collect();
        loop {
            let mut changed = false;
            for (&t, pushes) in &trees {
                let Some(pushes) = pushes else { continue };
                let callee = |c: u16| match answer(c) {
                    Some(a) => a,
                    None => found
                        .get(&c)
                        .copied()
                        .unwrap_or_else(|| self.yields.borrow().get(&c).copied().flatten()),
                };
                let y = pushes
                    .iter()
                    .map(|&(push, own)| push.yields(own, callee))
                    .max_by_key(|&y| rank(y))
                    .unwrap_or(Some(false));
                if rank(y) > rank(found[&t]) {
                    found.insert(t, y);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let result = found.get(&tree).copied().flatten();
        self.yields.borrow_mut().extend(found);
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

impl Program for OwnerEnv<'_> {
    fn tree_named(&self, name: &str) -> Option<u16> {
        OwnerEnv::tree_named(self, name)
    }

    fn wrapper(&self, name: &str) -> Option<Arc<sima::wrapper::Wrapper>> {
        OwnerEnv::wrapper(self, name)
    }

    fn types(&self) -> Option<&sima::types::Types> {
        self.types.as_deref()
    }

    fn wrappers(&self) -> Vec<Arc<sima::wrapper::Wrapper>> {
        let Some(d) = &self.declarations else {
            return Vec::new();
        };
        d.wrappers()
            .filter(|w| self.tree_named(&w.name).is_none())
            .cloned()
            .collect()
    }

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
        if let Some(Ok(d)) = self.declaration(tree) {
            return Some(d.name.clone());
        }
        self.names
            .tree_identifier(tree)
            .filter(|id| function_name(id).as_deref() == Some(id.as_str()))
            .filter(|id| self.tree_named(id) == Some(tree))
    }

    fn declaration(&self, tree: u16) -> Option<Result<Arc<TreeDecl>, String>> {
        let d = self.declared(tree)?;
        Some(match self.mismatch(tree, d) {
            None => Ok(d.clone()),
            Some(why) => Err(why),
        })
    }

    /// What the analysis finds, or else what the declaration says.
    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields(tree)
            .or_else(|| self.declared(tree).and_then(|d| d.yields))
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

/// The nodes of `tree` reachable from its first, in no particular order.
fn reachable(tree: &Tree) -> impl Iterator<Item = usize> {
    let mut seen = vec![false; tree.nodes.len()];
    let mut stack = vec![0usize];
    let mut out = Vec::new();
    while let Some(i) = stack.pop() {
        if i >= seen.len() || seen[i] {
            continue;
        }
        seen[i] = true;
        out.push(i);
        for target in [tree.nodes[i].on_true, tree.nodes[i].on_false] {
            if let plumb_resources::bhav::Target::Node(n) = target {
                stack.push(n.into());
            }
        }
    }
    out.into_iter()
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

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::collections::BTreeMap;

    use plumb_source::sima::Map;

    use super::*;

    /// Global trees 0x0100 and 0x0101 call each other, and 0x0101 then sleeps.
    fn cycle() -> BTreeMap<ResourceKey, Cow<'static, [u8]>> {
        let src = r#"
bhav 0x0100 "A" {
    format 0x8009
    args 0
    locals 0
    tree_version 0x00000000

    call global 0x0101 (0)                       -> true else false
}

bhav 0x0101 "B" {
    format 0x8009
    args 1
    locals 0
    tree_version 0x00000000

    call global 0x0100 ()                        -> n1 else n1
n1:
    sleep(ticks: param[0])                        -> true
}
"#;
        simantics_asm::assemble(src)
            .unwrap()
            .into_iter()
            .map(|a| (bhav_key(GLOBAL_GROUP, a.instance as u16), Cow::Owned(a.bhav.to_bytes())))
            .collect()
    }

    /// Trees that call each other get the same answer whichever is asked first.
    #[test]
    fn yields_in_a_cycle_dont_depend_on_the_order() {
        let resources = cycle();
        let map = Map(&resources);
        for order in [[0x0100, 0x0101], [0x0101, 0x0100]] {
            let env = OwnerEnv::new(&map, Symbols::new(), None, None);
            for tree in order {
                assert_eq!(env.tree_yields(tree), Some(true), "{tree:#X} asked after {order:X?}");
            }
        }
    }
}
