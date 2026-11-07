//! Sima files in source trees: [`Compiler`], the [`Sima`] hook through which plumb-source builds
//! and unpacks `.sima` files, [`convert`], which turns a tree's `.sasm` files into Sima where
//! the trees build back to equivalent ones, and [`format()`], which formats `.sima` files.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use anyhow::Result;
use plumb_core::{ResourceKey, TypeId};
use plumb_resources::Bhav;
use plumb_source::sima::{Compiled, Declared, Map, Sima, SimaFile};
use plumb_source::{Diagnostic, GLOBAL_GROUP, PackageSymbols, Resources, SourceTree};
use sima::ast::{Block, Callee, Function, NodeExpr, StmtKind};
use sima::program::Program;
use sima::types::Types;
use sima_decompile::Annotations;
use sima_program::{OwnerEnv, Results};
use simantics_asm::Scope;

mod carry;
mod format;

pub use carry::place as place_comments;
pub use format::{Formatted, format, format_text};

/// How many times a build compiles its Sima trees at most before their callees' results settle.
const PASSES: usize = 8;

/// Sima's decompiler and compiler as source trees use them. Trees decompile with every tree's
/// results over the package, the semi-globals' types and no library.
pub struct Compiler;

/// The object types of a set of resources: its semi-globals by name, with their attribute labels.
pub fn types(symbols: &PackageSymbols) -> Arc<Types> {
    let semiglobals: Vec<(String, u32)> = symbols
        .semiglobals()
        .into_iter()
        .filter_map(|(g, n)| Some((sima::types::group_type_name(&n)?, g)))
        .collect();
    Arc::new(Types::build(&Default::default(), &semiglobals, &|g| {
        symbols.attr_labels(g)
    }))
}

/// Every tree's results over `resources`.
fn results(resources: &dyn Resources, symbols: &PackageSymbols) -> Arc<Results> {
    Arc::new(Results::new(resources, None, &|g| symbols.semiglobal_of(g)))
}

impl Sima for Compiler {
    fn declared(&self, path: &str, text: &str) -> Result<Vec<Declared>, Diagnostic> {
        sima::parse::declared(text).map_err(|e| Diagnostic::at(path, text, e.offset..e.offset, &e.message))
    }

    fn compile(&self, files: &[SimaFile], resources: &dyn Resources, symbols: &PackageSymbols) -> Vec<Compiled> {
        self.compile_warning(files, resources, symbols, &mut Vec::new())
    }

    fn compile_warning(
        &self,
        files: &[SimaFile],
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        warnings: &mut Vec<Diagnostic>,
    ) -> Vec<Compiled> {
        let types = types(symbols);
        let mut problems: Vec<Vec<Diagnostic>> = vec![Vec::new(); files.len()];
        // Each function, with its file and instance.
        let mut units: Vec<(usize, Function, u32)> = Vec::new();
        for (i, f) in files.iter().enumerate() {
            let instance = |id: Option<u32>, name: &[u8]| id.or_else(|| f.allocated.get(name).copied());
            let Some(first) = first_tree(f) else {
                problems[i].push(Diagnostic::file(f.path, "declares no tree"));
                continue;
            };
            let parsed = sima::parse::parse_with(f.text, symbols.for_tree(f.group, first), Some(types.clone()));
            let file = match parsed {
                Ok(file) => file,
                Err(e) => {
                    problems[i].push(Diagnostic::at(f.path, f.text, e.offset..e.offset, &e.message));
                    continue;
                }
            };
            for mut function in file.functions {
                let name = function
                    .header
                    .name
                    .clone()
                    .unwrap_or_else(|| function.name.as_bytes().to_vec());
                let Some(id) = instance(function.header.id.map(u32::from), &name) else {
                    problems[i].push(at_function(f, &function.name, "has no instance"));
                    continue;
                };
                if Scope::of_tree(id) != Scope::of_tree(first) {
                    let message = "is in another scope than the file's first tree; a file's trees share their scope";
                    problems[i].push(at_function(f, &function.name, message));
                    continue;
                }
                function.header.id = Some(id as u16);
                units.push((i, function, id));
            }
        }
        // A Sima tree's results are the ones it declares.
        let declared: HashMap<(u32, u16), Vec<u16>> = units
            .iter()
            .map(|(i, f, id)| {
                let temps = f.results.as_ref().map_or(Vec::new(), |r| r.temps.clone());
                ((files[*i].group, *id as u16), temps)
            })
            .collect();
        // Other trees' results show in their callers, these among them: compiling again with the
        // results the compiled trees give settles them. Until they show, a callee returns as many
        // results as its calls bind, in temps 0, 1, …
        let mut binds: HashMap<(u32, u16), usize> = HashMap::new();
        for (i, function, id) in &units {
            let env = OwnerEnv::for_tree(resources, symbols, files[*i].group, *id);
            let mut calls = Vec::new();
            bound(&function.body, &|n| env.tree_named(n), &mut calls);
            for (tree, n) in calls {
                if let Some(g) = callee_group(tree, files[*i].group, *id, symbols) {
                    let most = binds.entry((g, tree)).or_default();
                    *most = (*most).max(n);
                }
            }
        }
        let mut built: BTreeMap<ResourceKey, Vec<u8>> = BTreeMap::new();
        let mut errors: Vec<Option<Diagnostic>> = Vec::new();
        let mut settled = false;
        // The trees the last pass changed, which keep changing if the passes run out.
        let mut changing: Vec<usize> = Vec::new();
        for _ in 0..PASSES {
            let view = Over {
                resources,
                built: &built,
            };
            let results = results(&view, symbols);
            let mut next = BTreeMap::new();
            errors = vec![None; units.len()];
            for (u, (i, function, id)) in units.iter().enumerate() {
                let f = &files[*i];
                let env = OwnerEnv::for_tree(&view, symbols, f.group, *id).with_results(results.clone());
                let callees = Callees {
                    env: &env,
                    group: f.group,
                    caller: *id,
                    symbols,
                    declared: &declared,
                    binds: &binds,
                };
                match sima_compile::compile(function, &callees) {
                    Ok(c) => {
                        next.insert(ResourceKey::new(TypeId::BHAV, f.group, *id, 0), c.bhav.to_bytes());
                    }
                    Err(e) => errors[u] = Some(at_function(f, &function.name, &e.message)),
                }
            }
            changing = (0..units.len())
                .filter(|&u| {
                    let key = ResourceKey::new(TypeId::BHAV, files[units[u].0].group, units[u].2, 0);
                    next.get(&key) != built.get(&key)
                })
                .collect();
            settled = next == built;
            built = next;
            if settled {
                break;
            }
        }
        if !settled {
            for &u in &changing {
                let (i, function, _) = &units[u];
                warnings.push(at_function(
                    &files[*i],
                    &function.name,
                    &format!(
                        "still changed after {PASSES} passes over its callers' and callees' results; \
                         it is built as the last pass left it"
                    ),
                ));
            }
        }
        for ((i, ..), e) in units.iter().zip(errors) {
            problems[*i].extend(e);
        }
        let mut out: Vec<Vec<(u32, Vec<u8>)>> = vec![Vec::new(); files.len()];
        for (i, _, id) in &units {
            if let Some(data) = built.remove(&ResourceKey::new(TypeId::BHAV, files[*i].group, *id, 0)) {
                out[*i].push((*id, data));
            }
        }
        out.into_iter()
            .zip(problems)
            .map(|(trees, p)| if p.is_empty() { Ok(trees) } else { Err(p) })
            .collect()
    }

    fn decompile(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        keys: &[ResourceKey],
    ) -> Vec<Result<String, String>> {
        decompile(resources, symbols, keys, &|_| None)
    }

    fn equivalent(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        key: ResourceKey,
        built: &[u8],
    ) -> Result<(), String> {
        let original = resources.get(&key).ok_or("missing")?;
        let original = Bhav::parse(&original).map_err(|e| e.to_string())?;
        let built = Bhav::parse(built).map_err(|e| e.to_string())?;
        let env = OwnerEnv::for_tree(resources, symbols, key.group, key.instance);
        sima_compile::equiv::equivalent(&original, &built, &|t| env.callee_args(t))
    }
}

/// A problem with the function `name` of `f`, at its name.
/// The BHAVs `keys` of `resources` as Sima files' text, with the comments `written` gives each,
/// or why one can't be.
fn decompile<'w>(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    keys: &[ResourceKey],
    written: &dyn Fn(ResourceKey) -> Option<&'w carry::Written>,
) -> Vec<Result<String, String>> {
    let results = results(resources, symbols);
    let types = types(symbols);
    keys.iter()
        .map(|key| {
            let data = resources.get(key).ok_or("missing")?;
            let bhav = Bhav::parse(&data).map_err(|e| e.to_string())?;
            let env = OwnerEnv::for_tree(resources, symbols, key.group, key.instance)
                .with_results(results.clone())
                .with_types(types.clone());
            let mut d =
                sima_decompile::decompile_annotated(key.instance as u16, &bhav, &env, 2, &Annotations::default());
            d.check.clone()?;
            let w = written(*key).cloned().unwrap_or_default();
            d.function.comments.before = w.before;
            d.function.body.comments.end = w.end;
            let mut extras = sima::print::Extras {
                webs: d.webs.clone(),
                types: Some(types.clone()),
                ..Default::default()
            };
            let (comments, nowhere) = carry::place(&d.function, env.context(), &extras, &bhav, w.nodes);
            if let Some(n) = nowhere.first() {
                return Err(format!("the comment on node {n} has no statement to go on"));
            }
            extras.comments = comments;
            Ok(sima::print::printed_with(&d.function, env.context(), &extras).text)
        })
        .collect()
}

/// The instance of a file's first tree, whose names its trees resolve with.
pub fn first_tree(f: &SimaFile) -> Option<u32> {
    let (id, name) = sima::parse::declared(f.text).ok()?.into_iter().next()?;
    id.or_else(|| f.allocated.get(&name).copied())
}

fn at_function(f: &SimaFile, name: &str, message: &str) -> Diagnostic {
    let at = f.text.find(&format!("fn {name}(")).map(|i| i + 3);
    match at {
        Some(i) => Diagnostic::at(f.path, f.text, i..i + name.len(), format!("`{name}` {message}")),
        None => Diagnostic::file(f.path, format!("`{name}` {message}")),
    }
}

/// The calls in `b` that bind results, by callee and the number of results they bind.
fn bound(b: &Block, tree_named: &dyn Fn(&str) -> Option<u16>, out: &mut Vec<(u16, usize)>) {
    for s in &b.stmts {
        if let StmtKind::LetCall(l) = &s.kind
            && let NodeExpr::Call(c) = &l.call
        {
            let tree = match &c.callee {
                Callee::Id(id) => Some(*id),
                Callee::Name(n) => tree_named(n),
                Callee::Method { .. } => None,
            };
            out.extend(tree.map(|t| (t, l.binds.len())));
        }
        for inner in s.kind.blocks() {
            bound(inner, tree_named, out);
        }
    }
}

/// The group of the tree a call of `tree` from the tree `caller` of `group` reaches, where the
/// group alone says: a private tree called from a semi-global one is the running object's.
fn callee_group(tree: u16, group: u32, caller: u32, symbols: &PackageSymbols) -> Option<u32> {
    match Scope::of_tree(tree as u32) {
        Some(Scope::Global) => Some(GLOBAL_GROUP),
        Some(Scope::Semiglobal) => Some(symbols.semiglobal_of(group).unwrap_or(group)),
        Some(Scope::Private) if Scope::of_tree(caller) == Some(Scope::Private) => Some(group),
        _ => None,
    }
}

/// The trees a function's calls reach, and their results: the ones a Sima tree declares, or else
/// what its callers show, or else temps 0, 1, … as many as its calls bind.
struct Callees<'a, 'b> {
    env: &'a OwnerEnv<'b>,
    group: u32,
    caller: u32,
    symbols: &'a PackageSymbols<'a>,
    declared: &'a HashMap<(u32, u16), Vec<u16>>,
    binds: &'a HashMap<(u32, u16), usize>,
}

impl Program for Callees<'_, '_> {
    fn context(&self) -> simantics_asm::Context<'_> {
        self.env.context()
    }

    fn tree_named(&self, name: &str) -> Option<u16> {
        self.env.tree_named(name)
    }

    fn results(&self, tree: u16) -> Option<Vec<u16>> {
        let group = callee_group(tree, self.group, self.caller, self.symbols);
        // A Sima tree that declares no results may still leave values its callers read.
        if let Some(temps) = group
            .and_then(|g| self.declared.get(&(g, tree)))
            .filter(|t| !t.is_empty())
        {
            return Some(temps.clone());
        }
        match self.env.result_temps(tree) {
            Some(mask) if mask != 0 => Some((0..8).filter(|k| mask & (1 << k) != 0).collect()),
            _ => {
                let n = *group.and_then(|g| self.binds.get(&(g, tree)))?;
                Some((0..n as u16).collect())
            }
        }
    }

    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.env.callee_yields(tree)
    }

    fn wrapper(&self, name: &str) -> Option<std::sync::Arc<sima::wrapper::Wrapper>> {
        self.env.wrapper(name)
    }
}

/// `resources` with the trees compiled so far over them.
struct Over<'a> {
    resources: &'a dyn Resources,
    built: &'a BTreeMap<ResourceKey, Vec<u8>>,
}

impl Resources for Over<'_> {
    fn keys(&self) -> Vec<ResourceKey> {
        let mut keys: BTreeSet<ResourceKey> = self.resources.keys().into_iter().collect();
        keys.extend(self.built.keys());
        keys.into_iter().collect()
    }

    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        match self.built.get(key) {
            Some(d) => Some(Cow::Borrowed(d)),
            None => self.resources.get(key),
        }
    }
}

/// A guard that may yield: the TTAB, the interaction and the guard tree. The game runs a guard at
/// once, so a guard that reaches a yielding primitive raises error 1105.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YieldingGuard {
    pub ttab: ResourceKey,
    pub interaction: usize,
    pub guard: u16,
}

/// The guards of the TTABs of `resources` that reach a node that yields through the trees of
/// `resources`. Other trees, the game's among them, count as not yielding: whether a tree
/// yields can turn on its arguments, which the analysis doesn't follow, and the game runs its
/// own trees as guards.
pub fn yielding_guards(resources: &dyn Resources, symbols: &PackageSymbols) -> Vec<YieldingGuard> {
    let mut out = Vec::new();
    for key in resources.keys().into_iter().filter(|k| k.type_id == TypeId::TTAB) {
        let Some(data) = resources.get(&key) else { continue };
        let Ok(ttab) = plumb_resources::Ttab::parse(&data) else {
            continue;
        };
        let plumb_resources::ttab::TtabBody::Table(table) = ttab.body else {
            continue;
        };
        for (i, interaction) in table.interactions.iter().enumerate() {
            let guard = interaction.guard;
            if guard == 0 {
                continue;
            }
            let env = OwnerEnv::for_tree(resources, symbols, key.group, guard.into());
            if seen_to_yield(&env, guard) {
                out.push(YieldingGuard {
                    ttab: key,
                    interaction: i,
                    guard,
                });
            }
        }
    }
    out
}

/// Whether `tree` reaches a node that yields through trees `env` holds.
fn seen_to_yield(env: &OwnerEnv, tree: u16) -> bool {
    env.tree_yields(tree) == Some(true)
}

/// What [`convert`] did.
#[derive(Debug, Default)]
pub struct Converted {
    /// The trees now in `.sima` files, with their paths.
    pub sima: Vec<(ResourceKey, String)>,
    /// The trees asked for that stay `.sasm`, with why.
    pub kept: Vec<(ResourceKey, String)>,
}

/// Turns the `.sasm` files of `tree` that hold one tree, or those of them at or under `paths`,
/// into `.sima` files where the trees build back to equivalent trees ([`plumb_source::to_sima`]).
pub fn convert(tree: &mut SourceTree, base: Option<&PackageSymbols>, paths: Option<&[String]>) -> Result<Converted> {
    let built = plumb_source::build(
        tree,
        &plumb_source::BuildOptions {
            base,
            sima: Some(&Compiler),
            colours: None,
        },
    )?;
    let resources: BTreeMap<ResourceKey, Cow<[u8]>> = built
        .resources
        .iter()
        .map(|(k, d)| (*k, Cow::Owned(d.to_vec())))
        .collect();
    let origin: BTreeMap<ResourceKey, String> = built.origin.iter().map(|(k, p)| (*k, (*p).to_owned())).collect();
    drop(built);
    let wanted = |path: &str| {
        paths.is_none_or(|ps| {
            ps.iter().any(|p| {
                let p = p.trim_end_matches('/');
                path == p || path.strip_prefix(p).is_some_and(|r| r.starts_with('/'))
            })
        })
    };
    let mut trees_in: HashMap<&str, usize> = HashMap::new();
    for (key, path) in &origin {
        if key.type_id == TypeId::BHAV {
            *trees_in.entry(path).or_default() += 1;
        }
    }
    let mut out = Converted::default();
    let mut trees = Vec::new();
    for (key, path) in &origin {
        if key.type_id != TypeId::BHAV || !path.ends_with(".sasm") || !wanted(path) {
            continue;
        }
        if trees_in[path.as_str()] > 1 {
            out.kept.push((*key, format!("{path} holds several trees")));
            continue;
        }
        trees.push((*key, path.clone()));
    }
    let map = Map(&resources);
    let symbols = PackageSymbols::layered(&map, base);
    let written = trees
        .iter()
        .filter_map(|(key, path)| {
            let text = std::str::from_utf8(tree.files.get(path)?).ok()?;
            let w = carry::written(text, *key, &map, &symbols);
            (!w.is_empty()).then_some((*key, w))
        })
        .collect();
    let carrying = carry::Carrying { written };
    let conversion = plumb_source::to_sima(tree, &map, &symbols, base, &carrying, trees)?;
    out.kept.extend(conversion.kept);
    out.sima = conversion
        .sima
        .into_iter()
        .map(|key| {
            let path = origin[&key].strip_suffix(".sasm").unwrap_or(&origin[&key]).to_owned();
            (key, format!("{path}.sima"))
        })
        .collect();
    Ok(out)
}
