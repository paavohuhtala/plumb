//! Sima for the CLI: decompiling trees in the context of a set of resources.

use std::cell::RefCell;
use std::collections::HashMap;

use plumb_core::{ResourceKey, TypeId};
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima_decompile::{Decompiled, Env, function_name};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::semantics::Push;
use simantics_ir::{Tree, effects};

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
        self.names.unique_tree(tree).and_then(function_name)
    }

    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields(tree)
    }
}

/// Decompiles a BHAV in its surroundings and prints it.
pub fn decompile(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
) -> (String, Decompiled) {
    let (text, d, _) = decompile_checked(resources, symbols, key, bhav, false);
    (text, d)
}

/// [`decompile`], and with `check_parse` whether the text parses back to the same function.
pub fn decompile_checked(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    key: ResourceKey,
    bhav: &Bhav,
    check_parse: bool,
) -> (String, Decompiled, Result<(), String>) {
    let env = ViewEnv::new(resources, symbols, key.group, key.instance);
    let d = sima_decompile::decompile(key.instance as u16, bhav, &env);
    let text = sima::print::function(&d.function, env.context());
    let parsed = if check_parse { reparse(&text, &d, &env) } else { Ok(()) };
    (text, d, parsed)
}

/// Whether `text`, the printed form of `d`, parses back to the same function, comments aside.
pub fn reparse(text: &str, d: &Decompiled, env: &ViewEnv) -> Result<(), String> {
    let parsed = sima::parse::parse(text, env.names.clone()).map_err(|e| e.to_string())?;
    let mut want = d.function.clone();
    want.clear_notes();
    match &parsed.functions[..] {
        [f] if *f == want => Ok(()),
        [f] => Err(first_difference(&sima::print::function(f, env.context()), text)),
        _ => Err(format!("{} functions", parsed.functions.len())),
    }
}

/// The first line where two texts differ.
fn first_difference(a: &str, b: &str) -> String {
    match a.lines().zip(b.lines()).enumerate().find(|(_, (x, y))| x != y) {
        Some((i, (x, y))) => format!("line {}: `{}` parses as `{}`", i + 1, y.trim(), x.trim()),
        None => "the trees differ, the text doesn't".to_owned(),
    }
}
