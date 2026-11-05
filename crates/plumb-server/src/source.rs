//! A tree's source: its Sima or `.sasm`, for one owner or for every user of a shared tree.
//! Design: `docs/tree-source-design.md`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::{ResourceKey, TypeId};
use plumb_db::Index;
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima_decompile::{Env, function_name};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::semantics::Push;
use simantics_ir::{Tree, effects};

use crate::workspace::{self, BadRequest, parse_key};

/// The syntaxes a tree can be read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Syntax {
    Sima,
    /// `.sasm` with only what the game reads.
    Sasm,
    /// `.sasm` byte for byte, as source trees store it.
    SasmExact,
}

impl Syntax {
    pub fn name(self) -> &'static str {
        match self {
            Syntax::Sima => "sima",
            Syntax::Sasm => "sasm",
            Syntax::SasmExact => "sasm_exact",
        }
    }
}

impl std::str::FromStr for Syntax {
    type Err = BadRequest;
    fn from_str(s: &str) -> Result<Self, BadRequest> {
        match s {
            "sima" => Ok(Syntax::Sima),
            "sasm" => Ok(Syntax::Sasm),
            "sasm_exact" => Ok(Syntax::SasmExact),
            _ => Err(BadRequest(format!("unknown syntax {s}: sima, sasm or sasm_exact"))),
        }
    }
}

/// The source of the tree `key` (a BHAV key or `plumb:tree/<group>/<instance>`) in `syntax`,
/// run by the object in group `owner`. A private tree's owner is its own group; a shared tree
/// without one is read for all its users.
pub fn source(index: &Index, key: &str, syntax: Syntax, owner: Option<&str>) -> Result<api::Source> {
    let key = key.replacen("plumb:tree/", "plumb:BHAV/", 1);
    let query = parse_key(&key)?;
    if query.type_id != TypeId::BHAV {
        bail!(BadRequest(format!("{query} is not a tree")));
    }
    let Some(winner) = index.winner_of(&query)? else {
        bail!(BadRequest(format!("{query} is not loaded")));
    };
    let instance = query.instance;
    let scope = Scope::of_tree(instance);
    let tree_group = query.scope();
    let groups = index.groups()?;
    let owner = match (scope, owner) {
        (Some(Scope::Private) | None, _) => Some(tree_group),
        (_, None) => None,
        (_, Some(o)) => {
            let Ok(g) = u32::from_str_radix(o.trim_start_matches("0x"), 16) else {
                bail!(BadRequest(format!("owner {o} is not a group in hex")));
            };
            let g = i64::from(g);
            if scope == Some(Scope::Semiglobal) && groups.semiglobal_of(g) != Some(tree_group) {
                bail!(BadRequest(format!("{g:08X} doesn't use the library of {query}")));
            }
            Some(g)
        }
    };
    let owner_hex = owner.map(|g| format!("{g:08X}"));
    let mut version = std::collections::hash_map::DefaultHasher::new();
    (winner.hash, &owner_hex, syntax, env!("CARGO_PKG_VERSION")).hash(&mut version);
    let version = format!("{:016x}", version.finish());

    let disassembled = |partial: Option<String>, diagnostics: Vec<api::SourceDiagnostic>| -> Result<api::Source> {
        let text = workspace::read(index, &key)?;
        Ok(api::Source {
            key: query.to_string(),
            syntax: Syntax::SasmExact.name().to_owned(),
            origin: "disassembled".to_owned(),
            path: None,
            owner: owner_hex.clone(),
            partial,
            text: text.text.unwrap_or_default(),
            tokens: Vec::new(),
            map: Vec::new(),
            diagnostics,
            version: version.clone(),
        })
    };
    match syntax {
        Syntax::SasmExact => return disassembled(None, Vec::new()),
        Syntax::Sasm => {
            let mut s = disassembled(
                Some("operand bits the game doesn't read are still shown".to_owned()),
                Vec::new(),
            )?;
            s.syntax = Syntax::Sasm.name().to_owned();
            return Ok(s);
        }
        Syntax::Sima => {}
    }

    // The groups whose trees and names the code can reach.
    let mut scopes = vec![tree_group];
    let object = owner;
    let semiglobal = match scope {
        Some(Scope::Semiglobal) => Some(tree_group),
        _ => owner.and_then(|o| groups.semiglobal_of(o)),
    };
    scopes.extend(owner);
    scopes.extend(semiglobal);
    scopes.push(i64::from(plumb_db::GLOBAL_GROUP));
    scopes.sort_unstable();
    scopes.dedup();
    let view = index.group_view(&scopes)?;
    let symbols = PackageSymbols::new(&view);
    let group = |g: i64| u32::try_from(g).unwrap_or(u32::MAX);
    let names = match owner {
        Some(o) => symbols.for_object(group(o)),
        None => symbols.for_tree(group(tree_group), instance),
    };
    let env = OwnerEnv {
        resources: &view,
        names,
        frame: Frame::new(),
        object: object.map(group),
        semiglobal: semiglobal.map(group),
        yields: RefCell::new(HashMap::new()),
    };
    let bhav_key = ResourceKey {
        type_id: TypeId::BHAV,
        group: group(tree_group),
        instance,
        resource: query.resource.unwrap_or(0),
    };
    let Some(bhav) = view.get(&bhav_key).and_then(|d| Bhav::parse(&d).ok()) else {
        bail!("{query} can't be parsed");
    };
    let d = sima_decompile::decompile(instance as u16, &bhav, &env);
    if let Err(why) = &d.check {
        let failed = diagnostic(
            "error",
            "decompile_failed",
            format!("The decompiler's structural check failed: {why}"),
        );
        return disassembled(None, vec![failed]);
    }
    let text = sima::print::function(&d.function, env.context());
    let s = &d.stats;
    let mut diagnostics = Vec::new();
    let mut note = |n: usize, code: &str, one: &str, many: &str| {
        if n > 0 {
            let what = if n == 1 {
                one.to_owned()
            } else {
                many.replace('#', &n.to_string())
            };
            diagnostics.push(diagnostic("info", code, what));
        }
    };
    note(
        s.gotos,
        "goto",
        "One jump has no structured form.",
        "# jumps have no structured form.",
    );
    note(
        s.labelled,
        "labelled_jump",
        "One break or continue leaves an outer loop.",
        "# breaks or continues leave an outer loop.",
    );
    note(
        s.copies,
        "copied_tail",
        "One node is printed in more than one place.",
        "# nodes are printed in more than one place.",
    );
    note(
        s.unreachable,
        "unreachable",
        "One node can't be reached and is left out.",
        "# nodes can't be reached and are left out.",
    );
    Ok(api::Source {
        key: query.to_string(),
        syntax: Syntax::Sima.name().to_owned(),
        origin: "decompiled".to_owned(),
        path: None,
        owner: owner_hex,
        partial: None,
        text,
        tokens: Vec::new(),
        map: Vec::new(),
        diagnostics,
        version,
    })
}

fn diagnostic(severity: &str, code: &str, message: String) -> api::SourceDiagnostic {
    api::SourceDiagnostic {
        severity: severity.to_owned(),
        code: code.to_owned(),
        message,
        range: None,
        nodes: Vec::new(),
    }
}

/// What a tree's calls reach when the object in `object` runs it: global trees from the global
/// group, semi-global ones from `semiglobal`, private ones from `object`. Without an object,
/// private calls stay unresolved.
struct OwnerEnv<'a> {
    resources: &'a dyn Resources,
    names: Symbols,
    frame: Frame,
    object: Option<u32>,
    semiglobal: Option<u32>,
    yields: RefCell<HashMap<u16, Option<bool>>>,
}

impl OwnerEnv<'_> {
    fn callee(&self, tree: u16) -> Option<Bhav> {
        let group = match Scope::of_tree(tree as u32)? {
            Scope::Global => plumb_db::GLOBAL_GROUP,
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
}
