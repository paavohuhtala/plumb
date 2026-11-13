//! A tree's source: its Sima or `.sasm`, for one owner or for every user of a shared tree.
//! Design: `docs/tree-source-design.md`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::{ResourceKey, TypeId};
use plumb_db::Index;
use plumb_resources::Bhav;
use plumb_source::{PackageSymbols, Resources};
use sima::print::Ref;
use sima::program::{Program, function_name};
use sima_decompile::Unresolved;
use sima_program::OwnerEnv;
use simantics_asm::Context;
use simantics_asm::symbols::{Scope, Symbols};
use simantics_ir::summary::Summary;

use crate::cache::lock;
use crate::workspace::{BadRequest, NotFound, parse_key};

pub use api::Syntax;

/// A tree to read.
#[derive(Debug, Clone, Copy)]
pub struct SourceRequest<'a> {
    /// A BHAV key or `plumb:tree/<group>/<instance>`.
    pub key: &'a str,
    pub syntax: Syntax,
    /// The group of the object running the tree. A private tree's owner is its own group; a
    /// shared tree without one is read for all its users.
    pub owner: Option<&'a str>,
    /// A copy other than the winning one, by its content hash, as the override stack and pack
    /// history list them.
    pub copy: Option<&'a str>,
}

impl<'a> SourceRequest<'a> {
    /// The winning copy of `key` for all its users.
    pub fn new(key: &'a str, syntax: Syntax) -> Self {
        Self {
            key,
            syntax,
            owner: None,
            copy: None,
        }
    }
}

/// What sources are read with besides the indexes: the annotations, and the sources already
/// made from the index at `generation`.
#[derive(Clone)]
pub struct Sources<'a> {
    pub annotations: &'a crate::annotations::Store,
    pub library: &'a crate::library::Store,
    pub cache: &'a SourceCache,
    pub generation: u64,
    /// The temps shared trees return results in over the whole load order, once computed;
    /// without it they are computed over the scopes a tree reaches.
    pub results: Option<std::sync::Arc<sima_program::Results>>,
}

/// The source `request` names. Comments from the tree's annotations print above their nodes
/// when the annotations were written against this copy of the tree.
pub fn source(
    index: &Index,
    groups: &plumb_db::Groups,
    sources: Sources,
    request: SourceRequest,
) -> Result<api::Source> {
    let SourceRequest {
        key,
        syntax,
        owner,
        copy,
    } = request;
    let Sources {
        annotations: store,
        library,
        cache,
        generation,
        results,
    } = sources;
    if syntax == Syntax::Disasm {
        bail!(crate::workspace::BadRequest(
            "disasm is a Lua script's listing; a tree reads as sima, sasm or sasm_exact".to_owned()
        ));
    }
    if matches!(crate::entity::Address::parse(key), Ok(crate::entity::Address::Lua(_))) {
        bail!(crate::workspace::BadRequest(
            "a Lua script has no sima or sasm form: read it without a syntax, or as disasm".to_owned()
        ));
    }
    let library = library.snapshot(index, generation)?;
    let mut reach = Reach::new(index, groups, key, owner)?;
    let whole_program = results.is_some();
    reach.results = results;
    reach.declarations = (!library.declarations.is_empty()).then(|| library.declarations.clone());
    let content = match copy {
        Some(want) => {
            let (_, hash, data) = crate::workspace::copy_contents(index, &reach.query, want)?;
            reach.copy = Some(Bhav::parse(&data)?);
            hash
        }
        None => reach.winner.hash,
    };
    let Reach {
        instance,
        tree_group,
        owner,
        ..
    } = &reach;
    let (instance, tree_group, owner) = (*instance, *tree_group, *owner);
    let owner_hex = owner.map(|g| index.group_text(g)).transpose()?;
    let tree_uri = format!("plumb:tree/{}/{instance:X}", reach.query.group);
    let _ = tree_group;
    let hash = hex(&content);
    let annotations = store.get(&tree_uri);
    let mut notes = Vec::new();
    if syntax == Syntax::Sima
        && let Some(message) = library_problems(&library.problems)
    {
        notes.push(diagnostic(api::Severity::Warning, "library_problem", message));
    }
    let fresh = annotations.as_ref().filter(|a| a.hash.eq_ignore_ascii_case(&hash));
    let variables: Vec<Variable> = fresh
        .map(|a| {
            a.variables
                .iter()
                .map(|(v, (name, ty))| Variable {
                    address: v.clone(),
                    name: name.clone(),
                    ty: ty.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    let comments = match &annotations {
        Some(a) if a.hash.eq_ignore_ascii_case(&hash) => a.comments.clone(),
        Some(a) => {
            notes.push(diagnostic(
                api::Severity::Warning,
                "stale_annotations",
                format!(
                    "The annotations in {} were written against another copy of this tree and are not shown.",
                    a.path.display()
                ),
            ));
            Default::default()
        }
        None => Default::default(),
    };
    let applied = annotations.as_ref().map(|a| api::SourceAnnotations {
        path: a.path.display().to_string(),
        stale: !a.hash.eq_ignore_ascii_case(&hash),
        variables: a
            .variables
            .iter()
            .map(|(v, (name, type_name))| api::VariableAnnotation {
                address: format!("{tree_uri}#{v}"),
                name: name.clone(),
                type_name: type_name.clone(),
            })
            .collect(),
        comments: a
            .comments
            .iter()
            .map(|(&node, text)| api::NodeComment {
                node,
                text: text.clone(),
            })
            .collect(),
    });
    let mut version = std::collections::hash_map::DefaultHasher::new();
    (
        &tree_uri,
        content,
        &owner_hex,
        syntax,
        generation,
        env!("CARGO_PKG_VERSION"),
    )
        .hash(&mut version);
    annotations.as_ref().map(|a| &a.text).hash(&mut version);
    whole_program.hash(&mut version);
    library.stamp.hash(&mut version);
    let version = format!("{:016x}", version.finish());
    if let Some(hit) = cache.get(&version) {
        return Ok(hit);
    }
    let made = make(
        index, &reach, syntax, &owner_hex, notes, comments, variables, applied, &version,
    )?;
    cache.insert(version, made.clone());
    Ok(made)
}

/// The source of the tree `reach` names, for [`source`] to cache.
#[allow(clippy::too_many_arguments)]
fn make(
    index: &Index,
    reach: &Reach,
    syntax: Syntax,
    owner_hex: &Option<String>,
    mut notes: Vec<api::SourceDiagnostic>,
    comments: std::collections::BTreeMap<u16, String>,
    variables: Vec<Variable>,
    applied: Option<api::SourceAnnotations>,
    version: &str,
) -> Result<api::Source> {
    let Reach {
        query,
        instance,
        scope,
        tree_group,
        owner,
        semiglobal,
        ..
    } = reach;
    let (instance, scope, tree_group, owner, semiglobal) = (*instance, *scope, *tree_group, *owner, *semiglobal);

    let object = owner;
    let view = index.group_view(&reach.scopes)?;
    let symbols = PackageSymbols::new(&view);
    let types = types(index, &symbols, reach.declarations.as_deref())?;
    let env = reach.env(&view, &symbols, Some(types.clone()));
    let bhav = reach.bhav(&view)?;
    let disassembled = |syntax: Syntax, diagnostics: Vec<api::SourceDiagnostic>| {
        let frame = symbols.frame(group(tree_group), instance);
        let cx = Context {
            symbols: env.owner.names(),
            frame: &frame,
        };
        let d =
            simantics_asm::disasm::disassemble_annotated(instance, &bhav, cx, syntax == Syntax::SasmExact, &comments);
        let text_lines: Vec<&str> = d.text.split('\n').collect();
        let map = d
            .lines
            .iter()
            .enumerate()
            .map(|(node, &line)| {
                let len = text_lines.get(line as usize).map_or(0, |l| l.encode_utf16().count()) as u32;
                let at = |column| api::Position { line, column };
                api::NodeSpans {
                    node: node as u16,
                    ranges: vec![api::TextRange {
                        start: at(4.min(len)),
                        end: at(len),
                    }],
                }
            })
            .collect();
        api::Source {
            key: query.to_string(),
            syntax,
            origin: api::SourceOrigin::Disassembled,
            path: None,
            owner: owner_hex.clone(),
            partial: None,
            text: d.text,
            tokens: Vec::new(),
            map,
            diagnostics,
            version: version.to_owned(),
            annotations: applied.clone(),
            declarations: Vec::new(),
        }
    };
    if syntax != Syntax::Sima {
        return Ok(disassembled(syntax, notes));
    }
    // Annotated types, by any node of the variable's web.
    let mut typed = sima_decompile::types::Annotations::default();
    for v in &variables {
        let (Some(key), Some(t)) = (web_key(&v.address), v.ty.as_deref()) else {
            continue;
        };
        let mut c = simantics_asm::cursor::Cursor::new(t);
        match sima::library::ty(&mut c) {
            Ok(parsed) if c.pos() == t.len() => {
                typed.types.insert(key, parsed);
            }
            _ => notes.push(diagnostic(
                api::Severity::Warning,
                "ignored_annotation",
                format!("The type {t} for {} is not used: it is not a type.", v.address),
            )),
        }
    }
    let d = sima_decompile::decompile_annotated(instance as u16, &bhav, &env, 2, &typed);
    if let Err(why) = &d.check {
        let failed = diagnostic(
            api::Severity::Error,
            "decompile_failed",
            format!("The decompiler's structural check failed: {why}"),
        );
        notes.insert(0, failed);
        return Ok(disassembled(Syntax::SasmExact, notes));
    }
    let tree_uri = format!("plumb:tree/{}/{instance:X}", query.group);
    let targets = Targets {
        tree: tree_uri.clone(),
        own: query.group.to_string(),
        scope,
        object: object.map(|g| index.group_text(g)).transpose()?,
        semiglobal: semiglobal.map(|g| index.group_text(g)).transpose()?,
        owner: owner_hex.clone(),
    };
    // The library's declarations of the tree and its callees: followed, or why not.
    let mut declarations = Vec::new();
    let mut taken = std::collections::HashSet::new();
    for (tree, declared) in &d.declarations {
        let uri = if u32::from(*tree) == instance {
            tree_uri.clone()
        } else {
            let Some(uri) = targets.of(&Ref::Tree {
                instance: *tree,
                scope: None,
            }) else {
                continue;
            };
            uri.split('?').next().unwrap_or(&uri).to_owned()
        };
        match declared {
            Ok(decl) => {
                if u32::from(*tree) == instance {
                    taken.extend(decl.params.iter().filter_map(|p| p.name.clone()));
                }
                declarations.push(api::SourceDeclaration {
                    tree: uri,
                    name: decl.name.clone(),
                    path: decl.at.path.display().to_string(),
                    line: decl.at.line as u32,
                });
            }
            Err(why) => {
                let at = env
                    .owner
                    .declared(*tree)
                    .map(|decl| format!(" in {} line {}", decl.at.path.display(), decl.at.line))
                    .unwrap_or_default();
                notes.push(diagnostic(
                    api::Severity::Warning,
                    "stale_declaration",
                    format!("The declaration of {uri}{at} is not used: {why}."),
                ));
            }
        }
    }
    // Names by the web their address resolves to, so they follow the variable when the
    // analysis merges or splits webs. An address that resolves to nothing is orphaned.
    let resolved = |address: &str| {
        let (kind, index, site) = web_key(address)?;
        Some((kind, index, sima_decompile::types::resolve(&d.webs, kind, index, site)?))
    };
    let mut names = std::collections::BTreeMap::new();
    for v in &variables {
        let (Some(name), Some(key)) = (&v.name, resolved(&v.address)) else {
            continue;
        };
        if !crate::annotations::is_variable_name(name) || names.contains_key(&key) || !taken.insert(name.clone()) {
            let address = &v.address;
            notes.push(diagnostic(
                api::Severity::Warning,
                "ignored_annotation",
                format!(
                    "The name {name} for {address} is not used: it is not a variable name, another variable or parameter has it, or another annotation names the same variable."
                ),
            ));
            continue;
        }
        names.insert(key, name.clone());
    }
    for c in &d.type_conflicts {
        let site = match c.def {
            sima::ast::DefSite::Entry => "entry".to_owned(),
            sima::ast::DefSite::Node(n) => format!("n{n}"),
        };
        let types: Vec<String> = c.types.iter().map(ToString::to_string).collect();
        notes.push(diagnostic(
            api::Severity::Info,
            "type_conflict",
            format!(
                "{}[{}]@{site} could be {}, so it prints without a type.",
                c.kind.name(),
                c.index,
                types.join(" or ")
            ),
        ));
    }
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        comments,
        names,
        types: Some(types),
        ..Default::default()
    };
    let printed = sima::print::printed_with(&d.function, env.context(), &extras);
    let lines = Lines::new(&printed.text);
    // A constant's value, from the BCON its scope reaches, as the view stores its group.
    let mut tables: HashMap<(u32, u16), Option<plumb_resources::bcon::Bcon>> = HashMap::new();
    let mut constant = |r: &Ref| -> Option<String> {
        let Ref::Bcon {
            scope: at,
            instance: table,
            entry: Some(entry),
        } = r
        else {
            return None;
        };
        let g = match at {
            Some(Scope::Global) => plumb_db::GLOBAL_GROUP,
            Some(Scope::Semiglobal) => group(semiglobal?),
            Some(Scope::Private) | None => match scope {
                Some(Scope::Private) | None => group(tree_group),
                _ => group(object?),
            },
        };
        let bcon = tables.entry((g, *table)).or_insert_with(|| {
            let key = ResourceKey {
                type_id: TypeId::BCON,
                group: g,
                instance: u32::from(*table),
                resource: 0,
            };
            plumb_resources::bcon::Bcon::parse(&view.get(&key)?).ok()
        });
        bcon.as_ref()?.values.get(usize::from(*entry)).map(i16::to_string)
    };
    let tokens: Vec<api::Token> = printed
        .tokens
        .iter()
        .map(|t| api::Token {
            range: lines.range(t.start, t.end),
            kind: token_kind(t.kind),
            target: t.refers.as_ref().and_then(|r| targets.of(r)),
            value: t.refers.as_ref().and_then(|r| match r {
                Ref::Variant { value, .. } => Some(value.to_string()),
                r => constant(r),
            }),
        })
        .collect();
    // Annotations whose variable or node the output no longer has, after the tree or the
    // analysis changed.
    let shown: std::collections::HashSet<&str> = tokens.iter().filter_map(|t| t.target.as_deref()).collect();
    let mut lost: Vec<String> = variables
        .iter()
        .filter(|v| {
            let stack = v.address.starts_with("stack@");
            let full = format!("{}#{}", targets.tree, v.address);
            resolved(&v.address).is_none() || (stack && !shown.contains(full.as_str()))
        })
        .map(|v| format!("{}#{}", targets.tree, v.address))
        .collect();
    lost.extend(
        extras_nodes_missing(&extras.comments, bhav.nodes.len())
            .into_iter()
            .map(|n| format!("{}#n{n}", targets.tree)),
    );
    if !lost.is_empty() {
        notes.push(diagnostic(
            api::Severity::Warning,
            "orphaned_annotation",
            format!(
                "These annotations name nothing in this tree any more: {}.",
                lost.join(", ")
            ),
        ));
    }
    let mut map: Vec<api::NodeSpans> = Vec::new();
    for span in &printed.spans {
        let range = lines.range(span.start, span.end);
        match map.iter_mut().find(|m| m.node == span.node) {
            Some(m) => m.ranges.push(range),
            None => map.push(api::NodeSpans {
                node: span.node,
                ranges: vec![range],
            }),
        }
    }
    let text = printed.text;
    let s = &d.stats;
    let mut diagnostics = notes;
    diagnostics.extend(env.call_diagnostics(&d.unresolved));
    if !d.dropped.is_empty() {
        let n = d.dropped.len();
        let message = if n == 1 {
            "One node can't be reached and is left out.".to_owned()
        } else {
            format!("{n} nodes can't be reached and are left out.")
        };
        diagnostics.push(api::SourceDiagnostic {
            nodes: d.dropped.clone(),
            ..diagnostic(api::Severity::Info, "unreachable", message)
        });
    }
    if !d.dead.is_empty() {
        let n = d.dead.len();
        let message = if n == 1 {
            "One store into a local nothing reads is left out.".to_owned()
        } else {
            format!("{n} stores into locals nothing reads are left out.")
        };
        diagnostics.push(api::SourceDiagnostic {
            nodes: d.dead.clone(),
            ..diagnostic(api::Severity::Info, "dead_store", message)
        });
    }
    let mut note = |n: usize, code: &str, one: &str, many: &str| {
        if n > 0 {
            let what = if n == 1 {
                one.to_owned()
            } else {
                many.replace('#', &n.to_string())
            };
            diagnostics.push(diagnostic(api::Severity::Info, code, what));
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
    Ok(api::Source {
        key: query.to_string(),
        syntax: Syntax::Sima,
        origin: api::SourceOrigin::Decompiled,
        path: None,
        owner: owner_hex.clone(),
        partial: None,
        text,
        tokens,
        map,
        diagnostics,
        version: version.to_owned(),
        annotations: applied,
        declarations,
    })
}

/// A variable's annotations, by its address within the tree (`local[0]@n4`).
struct Variable {
    address: String,
    name: Option<String>,
    ty: Option<String>,
}

/// Line starts of a text, to turn byte offsets into LSP positions.
struct Lines<'t> {
    text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    fn new(text: &'t str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { text, starts }
    }

    fn position(&self, offset: u32) -> api::Position {
        let offset = (offset as usize).min(self.text.len());
        let line = self.starts.partition_point(|&s| s <= offset) - 1;
        let start = self.starts[line];
        let column = self.text.get(start..offset).map_or(0, |s| s.encode_utf16().count());
        api::Position {
            line: line as u32,
            column: column as u32,
        }
    }

    fn range(&self, start: u32, end: u32) -> api::TextRange {
        api::TextRange {
            start: self.position(start),
            end: self.position(end),
        }
    }
}

/// Turns what a token refers to into a key URI or an annotation address.
struct Targets {
    /// `plumb:tree/<group>/<instance>` of the tree shown.
    tree: String,
    /// The groups as key URIs write them: `7FD46CD0`, or `local:<file stem>`.
    own: String,
    scope: Option<Scope>,
    object: Option<String>,
    semiglobal: Option<String>,
    owner: Option<String>,
}

impl Targets {
    /// The group a reference in `scope` reaches from the tree shown.
    fn group(&self, scope: Option<Scope>) -> Option<String> {
        match scope {
            Some(Scope::Global) => Some(format!("{:08X}", plumb_db::GLOBAL_GROUP)),
            Some(Scope::Semiglobal) => self.semiglobal.clone(),
            Some(Scope::Private) | None => match self.scope {
                Some(Scope::Private) | None => Some(self.own.clone()),
                _ => self.object.clone(),
            },
        }
    }

    fn of(&self, r: &Ref) -> Option<String> {
        Some(match r {
            Ref::Tree { instance, scope } => {
                let scope = scope.or(Scope::of_tree(u32::from(*instance)));
                let group = self.group(scope)?;
                let shared = scope != Some(Scope::Private);
                match (&self.owner, shared) {
                    (Some(owner), true) => format!("plumb:tree/{group}/{instance:X}?owner={owner}"),
                    _ => format!("plumb:tree/{group}/{instance:X}"),
                }
            }
            Ref::Bcon { scope, instance, entry } => {
                let group = self.group(*scope)?;
                match entry {
                    Some(e) => format!("plumb:BCON/{group}/{instance:X}#{e}"),
                    None => format!("plumb:BCON/{group}/{instance:X}"),
                }
            }
            Ref::String { scope, table, index } => {
                let group = self.group(Some(*scope))?;
                format!("plumb:STR#/{group}/{table:X}#{index}")
            }
            Ref::Guid(guid) => format!("plumb:object/{guid:08X}"),
            Ref::Slot {
                kind: sima::print::SlotKind::Stack,
                def,
                ..
            } => match def {
                Some(sima::print::DefSite::Node(n)) => format!("{}#stack@n{n}", self.tree),
                Some(sima::print::DefSite::Entry) => format!("{}#stack@entry", self.tree),
                None => format!("{}#stack", self.tree),
            },
            Ref::Slot { kind, index, def } => match def {
                Some(sima::print::DefSite::Node(n)) => format!("{}#{}[{index}]@n{n}", self.tree, kind.name()),
                Some(sima::print::DefSite::Entry) => format!("{}#{}[{index}]@entry", self.tree, kind.name()),
                None => format!("{}#{}[{index}]", self.tree, kind.name()),
            },
            Ref::Field { owner, value } => format!("plumb:field/{owner:X}/{value:X}"),
            Ref::Primitive { opcode } => format!("plumb:primitive/{opcode:X}"),
            Ref::Label(label) => format!("{}#'{label}", self.tree),
            Ref::Node(node) => format!("{}#n{node}", self.tree),
            Ref::Variant { .. } => return None,
        })
    }
}

/// The tree a request names, and the groups its code reaches for the owner asked for.
pub(crate) struct Reach {
    pub query: plumb_db::KeyQuery,
    pub winner: plumb_db::Winner,
    pub instance: u32,
    pub scope: Option<Scope>,
    pub tree_group: i64,
    /// The object running it; `None` for all users of a shared tree.
    pub owner: Option<i64>,
    pub semiglobal: Option<i64>,
    /// For a semi-global tree read for all users: each of them.
    pub users: Vec<i64>,
    /// Every group the code and its names can reach.
    pub scopes: Vec<i64>,
    /// A copy of the tree to read instead of the winning one.
    pub copy: Option<Bhav>,
    /// The temps shared trees return results in over the whole load order.
    pub results: Option<std::sync::Arc<sima_program::Results>>,
    /// The library's declarations, when it has any.
    pub declarations: Option<std::sync::Arc<sima::library::Declarations>>,
}

impl Reach {
    /// `key` is a BHAV key or `plumb:tree/<group>/<instance>`; `owner` a group in hex or
    /// `local:<file stem>`.
    pub fn new(index: &Index, groups: &plumb_db::Groups, key: &str, owner: Option<&str>) -> Result<Self> {
        let key = key.replacen("plumb:tree/", "plumb:BHAV/", 1);
        let query = parse_key(&key)?;
        if query.type_id != TypeId::BHAV {
            bail!(BadRequest(format!("{query} is not a tree")));
        }
        let Some(winner) = index.winner_of(&query)? else {
            bail!(NotFound(format!("{query} is not loaded")));
        };
        // Views skip what they can't read; the tree's own package says why.
        index.package(&winner.path)?;
        let instance = query.instance;
        let scope = Scope::of_tree(instance);
        let tree_group = query.scope();
        let owner = match (scope, owner) {
            (Some(Scope::Private) | None, _) => Some(tree_group),
            (_, None) => None,
            (_, Some(o)) => {
                let g = match o.strip_prefix("local:") {
                    Some(_) => format!("BHAV/{o}/0").parse::<plumb_db::KeyQuery>()?.scope(),
                    None => match u32::from_str_radix(o.trim_start_matches("0x"), 16) {
                        Ok(g) => i64::from(g),
                        Err(_) => bail!(BadRequest(format!("owner {o} is not a group in hex or local:<stem>"))),
                    },
                };
                if scope == Some(Scope::Semiglobal) && groups.semiglobal_of(g) != Some(tree_group) {
                    bail!(BadRequest(format!("{g:08X} doesn't use the library of {query}")));
                }
                Some(g)
            }
        };
        let semiglobal = match scope {
            Some(Scope::Semiglobal) => Some(tree_group),
            _ => owner.and_then(|o| groups.semiglobal_of(o)),
        };
        // Read for all users, a library's users share one view, where local groups' keys would
        // collide (a view gives them all group 0xFFFFFFFF), so only users in shared groups agree.
        let users: Vec<i64> = match (scope, owner) {
            (Some(Scope::Semiglobal), None) => groups
                .users(tree_group)
                .iter()
                .copied()
                .filter(|&u| u32::try_from(u).is_ok())
                .collect(),
            _ => Vec::new(),
        };
        let mut scopes = vec![tree_group];
        scopes.extend(owner);
        scopes.extend(semiglobal);
        scopes.extend(&users);
        scopes.push(i64::from(plumb_db::GLOBAL_GROUP));
        scopes.sort_unstable();
        scopes.dedup();
        Ok(Self {
            query,
            winner,
            instance,
            scope,
            tree_group,
            owner,
            semiglobal,
            users,
            scopes,
            copy: None,
            results: None,
            declarations: None,
        })
    }

    /// The decompiler's view of the program around the tree, over `view` of [`Self::scopes`].
    /// With `types`, Run Tree by Name nodes print as the methods the library declares.
    pub fn env<'a>(
        &self,
        view: &'a plumb_db::GroupView,
        symbols: &PackageSymbols,
        types: Option<std::sync::Arc<sima::types::Types>>,
    ) -> SourceEnv<'a> {
        let names = match self.owner {
            Some(o) => symbols.for_object(group(o)),
            None => symbols.for_tree(group(self.tree_group), self.instance),
        };
        let semiglobal = self.semiglobal.map(group);
        let with_shared = |env: OwnerEnv<'a>| {
            let env = match &self.results {
                Some(r) => env.with_results(r.clone()),
                None => env,
            };
            let env = match &self.declarations {
                Some(d) => env.with_declarations(d.clone()),
                None => env,
            };
            match &types {
                Some(t) => env.with_types(t.clone()),
                None => env,
            }
        };
        SourceEnv {
            owner: with_shared(OwnerEnv::new(view, names, self.owner.map(group), semiglobal)),
            users: self
                .users
                .iter()
                .map(|&u| with_shared(OwnerEnv::new(view, Symbols::default(), Some(group(u)), semiglobal)))
                .collect(),
            agreed: RefCell::new(HashMap::new()),
        }
    }

    pub fn bhav(&self, view: &plumb_db::GroupView) -> Result<Bhav> {
        if let Some(copy) = &self.copy {
            return Ok(copy.clone());
        }
        let key = ResourceKey {
            type_id: TypeId::BHAV,
            group: group(self.tree_group),
            instance: self.instance,
            resource: self.query.resource.unwrap_or(0),
        };
        match view.get(&key).and_then(|d| Bhav::parse(&d).ok()) {
            Some(b) => Ok(b),
            None => bail!("{} can't be parsed", self.query),
        }
    }
}

/// The types code prints and parses with: the library's declarations over every semi-global
/// library's type name, with attribute labels from the groups `symbols` reaches.
pub(crate) fn types(
    index: &Index,
    symbols: &PackageSymbols,
    declarations: Option<&sima::library::Declarations>,
) -> Result<std::sync::Arc<sima::types::Types>> {
    let semiglobals: Vec<(String, u32)> = index
        .semiglobal_names()?
        .into_iter()
        .filter_map(|(g, n)| Some((sima::types::group_type_name(&n)?, u32::try_from(g).ok()?)))
        .collect();
    let none = sima::library::Declarations::default();
    Ok(std::sync::Arc::new(sima::types::Types::build(
        declarations.unwrap_or(&none),
        &semiglobals,
        &|g| symbols.attr_labels(g),
    )))
}

/// A type as written, if the types know it.
pub(crate) fn known_type(types: &sima::types::Types, text: &str) -> Result<sima::ast::Type> {
    let mut c = simantics_asm::cursor::Cursor::new(text);
    match sima::library::ty(&mut c) {
        Ok(t) if c.pos() == text.len() && types.knows(&t) => Ok(t),
        Ok(t) if c.pos() == text.len() => bail!(BadRequest(format!(
            "{t} is not a known type: i16, bool, Object, Person, NeighborId, an object type, or Option of one"
        ))),
        _ => bail!(BadRequest(format!("{text} is not a type"))),
    }
}

/// The types for the tree `tree_uri`, as [`types`] makes them for its source.
pub(crate) fn types_for_tree(
    index: &Index,
    groups: &plumb_db::Groups,
    library: &crate::library::Store,
    generation: u64,
    tree_uri: &str,
) -> Result<std::sync::Arc<sima::types::Types>> {
    let snapshot = library.snapshot(index, generation)?;
    let reach = Reach::new(index, groups, tree_uri, None)?;
    let view = index.group_view(&reach.scopes)?;
    let symbols = PackageSymbols::new(&view);
    types(index, &symbols, Some(&snapshot.declarations))
}

/// What is wrong with the library files, when anything is: the first few problems.
fn library_problems(problems: &[sima::library::Problem]) -> Option<String> {
    const SHOWN: usize = 3;
    let first = problems.first()?;
    let at = |p: &sima::library::Problem| format!("{} line {}: {}", p.path.display(), p.line, p.message);
    Some(match problems.len() {
        1 => format!("The library has a problem, so a declaration is left out. {}", at(first)),
        n => {
            let shown: Vec<String> = problems.iter().take(SHOWN).map(at).collect();
            let more = if n > SHOWN {
                format!(" … {} more", n - SHOWN)
            } else {
                String::new()
            };
            format!(
                "The library has {n} problems, so declarations are left out. {}{more}",
                shown.join("; ")
            )
        }
    })
}

fn hex(bytes: &[u8]) -> String {
    plumb_core::hash::to_hex(bytes)
}

fn group(g: i64) -> u32 {
    u32::try_from(g).unwrap_or(u32::MAX)
}

fn diagnostic(severity: api::Severity, code: &str, message: String) -> api::SourceDiagnostic {
    api::SourceDiagnostic {
        severity,
        code: code.to_owned(),
        message,
        range: None,
        nodes: Vec::new(),
    }
}

fn token_kind(kind: sima::print::TokenKind) -> api::TokenKind {
    use sima::print::TokenKind as K;
    match kind {
        K::Keyword => api::TokenKind::Keyword,
        K::Name => api::TokenKind::Name,
        K::Call => api::TokenKind::Call,
        K::Primitive => api::TokenKind::Primitive,
        K::Operator => api::TokenKind::Operator,
        K::Number => api::TokenKind::Number,
        K::String => api::TokenKind::String,
        K::Comment => api::TokenKind::Comment,
        K::Constant => api::TokenKind::Constant,
        K::Label => api::TokenKind::Label,
        K::Anchor => api::TokenKind::Anchor,
    }
}

/// What a tree's calls reach for the owner asked for ([`OwnerEnv`]). Without an owner, private
/// calls resolve to what every one of `users` agrees on, or stay unresolved.
pub(crate) struct SourceEnv<'a> {
    pub(crate) owner: OwnerEnv<'a>,
    /// The objects running a shared tree read with no owner, each as its own owner.
    users: Vec<OwnerEnv<'a>>,
    agreed: RefCell<HashMap<u16, Agreement>>,
}

/// What the users of a shared tree have at a private instance.
#[derive(Debug, Clone)]
enum Agreement {
    /// None of them has a tree there.
    Missing,
    /// All of them have a tree with this name and parameter count.
    Agreed {
        name: String,
        args: u8,
        yields: Option<bool>,
    },
    /// They differ: each (name, parameter count) with how many users have it, users without a
    /// tree there counted under `None`. A call yields if any variant can.
    Divergent {
        variants: Vec<(Option<(String, u8)>, usize)>,
        yields: Option<bool>,
    },
}

impl SourceEnv<'_> {
    /// What running `tree` does, for this owner or, read for all users, for every one of them.
    pub fn summary(&self, tree: u16) -> Option<Summary> {
        if self.for_users(tree) {
            let all: Option<Vec<Summary>> = self.users.iter().map(|u| u.summary(tree)).collect();
            return all?.into_iter().reduce(union);
        }
        self.owner.summary(tree)
    }

    /// Whether a call is read for all users rather than for one owner.
    fn for_users(&self, tree: u16) -> bool {
        self.owner.object().is_none() && !self.users.is_empty() && Scope::of_tree(tree as u32) == Some(Scope::Private)
    }

    fn agreement(&self, tree: u16) -> Agreement {
        if let Some(a) = self.agreed.borrow().get(&tree) {
            return a.clone();
        }
        let mut variants: Vec<(Option<(String, u8)>, usize)> = Vec::new();
        let mut yields = Some(false);
        for user in &self.users {
            let found = user.callee(tree).map(|b| (tree_name(&b), b.arg_count));
            if found.is_some() {
                yields = match (yields, user.tree_yields(tree)) {
                    (Some(true), _) | (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                };
            }
            match variants.iter_mut().find(|(v, _)| *v == found) {
                Some((_, n)) => *n += 1,
                None => variants.push((found, 1)),
            }
        }
        variants.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let a = match &variants[..] {
            [] | [(None, _)] => Agreement::Missing,
            [(Some((name, args)), _)] => Agreement::Agreed {
                name: name.clone(),
                args: *args,
                yields,
            },
            _ => Agreement::Divergent { variants, yields },
        };
        self.agreed.borrow_mut().insert(tree, a.clone());
        a
    }

    /// `divergent_call` and `unresolved_call` for the calls the decompiler couldn't resolve,
    /// one per callee with the nodes calling it.
    fn call_diagnostics(&self, unresolved: &[Unresolved]) -> Vec<api::SourceDiagnostic> {
        let mut calls: Vec<(u16, Vec<u16>)> = Vec::new();
        for u in unresolved {
            match calls.iter_mut().find(|(t, _)| *t == u.tree) {
                Some((_, nodes)) => nodes.push(u.node),
                None => calls.push((u.tree, vec![u.node])),
            }
        }
        let users = self.users.len();
        let mut out = Vec::new();
        for (tree, nodes) in calls {
            let agreement = if self.for_users(tree) {
                self.agreement(tree)
            } else {
                Agreement::Missing
            };
            let (code, message) = match agreement {
                Agreement::Agreed { .. } => continue,
                Agreement::Missing if self.for_users(tree) => (
                    "unresolved_call",
                    format!("No object using this library has a private tree 0x{tree:04X}."),
                ),
                Agreement::Missing
                    if self.owner.object().is_some() || Scope::of_tree(u32::from(tree)) == Some(Scope::Global) =>
                {
                    (
                        "unresolved_call",
                        format!("No tree 0x{tree:04X} is loaded for this owner."),
                    )
                }
                Agreement::Missing => (
                    "unresolved_call",
                    format!("Tree 0x{tree:04X} is the running object's; choose an owner to resolve it."),
                ),
                Agreement::Divergent { variants, .. } => {
                    let list: Vec<String> = variants
                        .iter()
                        .map(|(v, n)| match v {
                            Some((name, 1)) => format!("\"{name}\" with 1 parameter in {n}"),
                            Some((name, args)) => format!("\"{name}\" with {args} parameters in {n}"),
                            None => format!("none in {n}"),
                        })
                        .collect();
                    let message = format!(
                        "Private tree 0x{tree:04X} differs between the {users} objects using this library: {}.",
                        list.join(", ")
                    );
                    ("divergent_call", message)
                }
            };
            out.push(api::SourceDiagnostic {
                nodes,
                ..diagnostic(api::Severity::Info, code, message)
            });
        }
        out
    }

    /// Whether a tree can yield: one of its nodes yields, or a call or push that may.
    fn tree_yields(&self, tree: u16) -> Option<bool> {
        if self.for_users(tree) {
            return match self.agreement(tree) {
                Agreement::Missing => None,
                Agreement::Agreed { yields, .. } | Agreement::Divergent { yields, .. } => yields,
            };
        }
        self.owner
            .tree_yields_with(tree, &|t| self.for_users(t).then(|| self.tree_yields(t)))
    }
}

/// What a call does when it may reach either tree: anything either does, and only the writes
/// both make.
fn union(a: Summary, b: Summary) -> Summary {
    let mut engine = a.engine;
    for kind in b.engine.iter() {
        engine.insert(kind);
    }
    Summary {
        reads: a.reads | b.reads,
        writes_on_true: a.writes_on_true & b.writes_on_true,
        writes_on_false: a.writes_on_false & b.writes_on_false,
        may_write: a.may_write | b.may_write,
        can_true: a.can_true || b.can_true,
        can_false: a.can_false || b.can_false,
        yields: a.yields || b.yields,
        engine,
        data: a.data || b.data,
        dynamic: a.dynamic || b.dynamic,
        dynamic_yield: a.dynamic_yield || b.dynamic_yield,
        unresolved: a.unresolved || b.unresolved,
    }
}

/// The nodes `comments` are on that the tree doesn't have.
fn extras_nodes_missing(comments: &std::collections::BTreeMap<u16, String>, nodes: usize) -> Vec<u16> {
    comments.keys().copied().filter(|&n| n as usize >= nodes).collect()
}

/// The printer's key for a variable address: `local[0]@n4` → (local, 0, node 4).
fn web_key(address: &str) -> Option<(sima::print::SlotKind, u16, sima::ast::DefSite)> {
    let (slot, def) = address.split_once('@')?;
    let (kind, index) = match slot {
        "stack" => ("stack", "0"),
        slot => slot.strip_suffix(']')?.split_once('[')?,
    };
    let kind = match kind {
        "local" => sima::print::SlotKind::Local,
        "temp" => sima::print::SlotKind::Temp,
        "param" => sima::print::SlotKind::Param,
        "stack" => sima::print::SlotKind::Stack,
        _ => return None,
    };
    let def = match def {
        "entry" => sima::ast::DefSite::Entry,
        n => sima::ast::DefSite::Node(n.strip_prefix('n')?.parse().ok()?),
    };
    Some((kind, index.parse().ok()?, def))
}

/// A tree's name: its filename up to the first NUL.
fn tree_name(bhav: &Bhav) -> String {
    let len = bhav
        .filename
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(bhav.filename.len());
    String::from_utf8_lossy(&bhav.filename[..len]).into_owned()
}

impl Program for SourceEnv<'_> {
    fn context(&self) -> Context<'_> {
        self.owner.context()
    }

    fn callee_args(&self, tree: u16) -> Option<u8> {
        if self.for_users(tree) {
            return match self.agreement(tree) {
                Agreement::Agreed { args, .. } => Some(args),
                _ => None,
            };
        }
        self.owner.callee_args(tree)
    }

    fn callee_name(&self, tree: u16) -> Option<String> {
        if self.for_users(tree) {
            return match self.agreement(tree) {
                Agreement::Agreed { name, .. } => function_name(&name),
                _ => None,
            };
        }
        self.owner.callee_name(tree)
    }

    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields(tree)
    }

    fn callee_summary(&self, tree: u16) -> Option<simantics_ir::dataflow::CallSummary> {
        self.summary(tree).map(|s| s.call())
    }

    fn result_temps(&self, tree: u16) -> Option<u8> {
        if self.for_users(tree) {
            return None;
        }
        self.owner.result_temps(tree)
    }

    fn types(&self) -> Option<&sima::types::Types> {
        self.owner.types()
    }

    fn wrappers(&self) -> Vec<std::sync::Arc<sima::wrapper::Wrapper>> {
        self.owner.wrappers()
    }

    fn declaration(&self, tree: u16) -> Option<Result<std::sync::Arc<sima::library::TreeDecl>, String>> {
        if self.for_users(tree) {
            return None;
        }
        self.owner.declaration(tree)
    }
}

/// Sources kept; the least recently used goes past this.
const SOURCE_CACHE: usize = 512;

/// Sources already made, by version. A version includes the index generation, so the names and
/// callees a source was made with can't outlive the index they came from.
#[derive(Default)]
pub struct SourceCache {
    entries: Mutex<Made>,
}

/// A use counter, and each source with the count it was last used at.
#[derive(Default)]
struct Made {
    tick: u64,
    sources: HashMap<String, (u64, api::Source)>,
}

impl SourceCache {
    fn get(&self, version: &str) -> Option<api::Source> {
        let mut made = lock(&self.entries);
        made.tick += 1;
        let tick = made.tick;
        let (used, source) = made.sources.get_mut(version)?;
        *used = tick;
        Some(source.clone())
    }

    fn insert(&self, version: String, source: api::Source) {
        let mut made = lock(&self.entries);
        if made.sources.len() >= SOURCE_CACHE
            && let Some(oldest) = made
                .sources
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(v, _)| v.clone())
        {
            made.sources.remove(&oldest);
        }
        made.tick += 1;
        let tick = made.tick;
        made.sources.insert(version, (tick, source));
    }

    /// Forgets every source, made from an index that has since been updated.
    pub fn clear(&self) {
        lock(&self.entries).sources.clear();
    }
}

#[cfg(test)]
mod tests {
    use sima::print::{DefSite, Ref, SlotKind};

    use super::*;

    #[test]
    fn positions_count_utf16_columns() {
        let lines = Lines::new("ab\nä😀c\n");
        let at = |o| {
            let p = lines.position(o);
            (p.line, p.column)
        };
        assert_eq!(at(0), (0, 0));
        assert_eq!(at(3), (1, 0));
        // ä is 2 bytes and one UTF-16 unit; 😀 is 4 bytes and two.
        assert_eq!(at(5), (1, 1));
        assert_eq!(at(9), (1, 3));
        // Past the end clamps to it.
        assert_eq!(at(99), (2, 0));
    }

    #[test]
    fn variable_addresses_parse() {
        assert_eq!(
            web_key("local[2]@n4"),
            Some((SlotKind::Local, 2, sima::ast::DefSite::Node(4)))
        );
        assert_eq!(
            web_key("temp[0]@entry"),
            Some((SlotKind::Temp, 0, sima::ast::DefSite::Entry))
        );
        assert_eq!(
            web_key("stack@n7"),
            Some((SlotKind::Stack, 0, sima::ast::DefSite::Node(7)))
        );
        assert_eq!(web_key("local[2]"), None);
        assert_eq!(web_key("attr[1]@n0"), None);
        assert_eq!(web_key("local[x]@n0"), None);
    }

    fn targets(own: &str, scope: Option<Scope>, owner: Option<&str>) -> Targets {
        Targets {
            tree: format!("plumb:tree/{own}/1001"),
            own: own.to_owned(),
            scope,
            object: owner.map(str::to_owned),
            semiglobal: Some("7F92832C".to_owned()),
            owner: owner.map(str::to_owned),
        }
    }

    #[test]
    fn local_trees_link_within_their_package() {
        let t = targets("local:foo", Some(Scope::Private), None);
        let tree = |instance| Ref::Tree { instance, scope: None };
        assert_eq!(t.of(&tree(0x1002)).as_deref(), Some("plumb:tree/local:foo/1002"));
        assert_eq!(t.of(&tree(0x2002)).as_deref(), Some("plumb:tree/7F92832C/2002"));
        assert_eq!(t.of(&tree(0x0105)).as_deref(), Some("plumb:tree/7FD46CD0/105"));
        let node = Ref::Slot {
            kind: SlotKind::Local,
            index: 1,
            def: Some(DefSite::Node(3)),
        };
        assert_eq!(t.of(&node).as_deref(), Some("plumb:tree/local:foo/1001#local[1]@n3"));
    }

    #[test]
    fn shared_trees_link_for_their_owner() {
        let t = targets("7F92832C", Some(Scope::Semiglobal), Some("7F2785FB"));
        let tree = |instance| Ref::Tree { instance, scope: None };
        assert_eq!(
            t.of(&tree(0x2003)).as_deref(),
            Some("plumb:tree/7F92832C/2003?owner=7F2785FB")
        );
        assert_eq!(t.of(&tree(0x1003)).as_deref(), Some("plumb:tree/7F2785FB/1003"));
        // Read for all users, private calls have no single group.
        let all = targets("7F92832C", Some(Scope::Semiglobal), None);
        assert_eq!(all.of(&tree(0x1003)), None);
    }

    #[test]
    fn syntaxes_parse() {
        assert_eq!("sasm_exact".parse::<Syntax>().ok(), Some(Syntax::SasmExact));
        assert!("sasm-exact".parse::<Syntax>().is_err());
    }
}
