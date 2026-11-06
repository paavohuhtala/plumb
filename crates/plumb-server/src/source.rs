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
use sima_decompile::{Env, Unresolved, function_name};
use simantics_asm::Context;
use simantics_asm::symbols::{Frame, Scope, Symbols};
use simantics_ir::semantics::Push;
use simantics_ir::summary::Summary;
use simantics_ir::{Tree, effects};

use crate::cache::lock;
use crate::workspace::{BadRequest, NotFound, parse_key};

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
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub annotations: &'a crate::annotations::Store,
    pub cache: &'a SourceCache,
    pub generation: u64,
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
        cache,
        generation,
    } = sources;
    let mut reach = Reach::new(index, groups, key, owner)?;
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
    let owner_hex = owner.map(|g| format!("{g:08X}"));
    let tree_uri = format!(
        "plumb:tree/{:X}/{instance:X}",
        u32::try_from(tree_group).unwrap_or(u32::MAX)
    );
    let hash = hex(&content);
    let annotations = store.get(&tree_uri);
    let mut notes = Vec::new();
    let fresh = annotations.as_ref().filter(|a| a.hash.eq_ignore_ascii_case(&hash));
    let variable_names: Vec<(String, String)> = fresh
        .map(|a| {
            a.variables
                .iter()
                .filter_map(|(v, (name, _))| Some((v.clone(), name.clone()?)))
                .collect()
        })
        .unwrap_or_default();
    let comments = match &annotations {
        Some(a) if a.hash.eq_ignore_ascii_case(&hash) => a.comments.clone(),
        Some(a) => {
            notes.push(diagnostic(
                "warning",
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
    let version = format!("{:016x}", version.finish());
    if let Some(hit) = cache.get(&version) {
        return Ok(hit);
    }
    let made = make(
        index,
        &reach,
        syntax,
        &owner_hex,
        notes,
        comments,
        variable_names,
        applied,
        &version,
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
    variable_names: Vec<(String, String)>,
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
    let env = reach.env(&view, &symbols);
    let bhav = reach.bhav(&view)?;
    let disassembled = |syntax: Syntax, diagnostics: Vec<api::SourceDiagnostic>| {
        let frame = symbols.frame(group(tree_group), instance);
        let cx = Context {
            symbols: &env.names,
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
            syntax: syntax.name().to_owned(),
            origin: "disassembled".to_owned(),
            path: None,
            owner: owner_hex.clone(),
            partial: None,
            text: d.text,
            tokens: Vec::new(),
            map,
            diagnostics,
            version: version.to_owned(),
            annotations: applied.clone(),
        }
    };
    if syntax != Syntax::Sima {
        return Ok(disassembled(syntax, notes));
    }
    let d = sima_decompile::decompile(instance as u16, &bhav, &env);
    if let Err(why) = &d.check {
        let failed = diagnostic(
            "error",
            "decompile_failed",
            format!("The decompiler's structural check failed: {why}"),
        );
        notes.insert(0, failed);
        return Ok(disassembled(Syntax::SasmExact, notes));
    }
    let mut names = std::collections::BTreeMap::new();
    let mut taken = std::collections::HashSet::new();
    for (address, name) in &variable_names {
        let Some(key) = web_key(address) else { continue };
        if !crate::annotations::is_variable_name(name) || !taken.insert(name.clone()) {
            notes.push(diagnostic(
                "warning",
                "ignored_annotation",
                format!(
                    "The name {name} for {address} is not used: it is not a variable name, or another variable has it."
                ),
            ));
            continue;
        }
        names.insert(key, name.clone());
    }
    let extras = sima::print::Extras {
        webs: d.webs.clone(),
        comments,
        names,
    };
    let printed = sima::print::printed_with(&d.function, env.context(), &extras);
    let lines = Lines::new(&printed.text);
    let targets = Targets {
        tree: format!("plumb:tree/{:X}/{instance:X}", group(tree_group)),
        own: group(tree_group),
        scope,
        object: object.map(group),
        semiglobal: semiglobal.map(group),
        owner: owner_hex.clone(),
    };
    let tokens: Vec<api::Token> = printed
        .tokens
        .iter()
        .map(|t| api::Token {
            range: lines.range(t.start, t.end),
            kind: t.kind.name().to_owned(),
            target: t.refers.as_ref().and_then(|r| targets.of(r)),
        })
        .collect();
    // Annotations whose variable or node the output no longer has, after the tree or the
    // analysis changed.
    let shown: std::collections::HashSet<&str> = tokens.iter().filter_map(|t| t.target.as_deref()).collect();
    let mut lost: Vec<String> = variable_names
        .iter()
        .map(|(address, _)| format!("{}#{address}", targets.tree))
        .filter(|a| !shown.contains(a.as_str()))
        .collect();
    lost.extend(
        extras_nodes_missing(&extras.comments, bhav.nodes.len())
            .into_iter()
            .map(|n| format!("{}#n{n}", targets.tree)),
    );
    if !lost.is_empty() {
        notes.push(diagnostic(
            "warning",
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
            ..diagnostic("info", "unreachable", message)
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
            ..diagnostic("info", "dead_store", message)
        });
    }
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
    Ok(api::Source {
        key: query.to_string(),
        syntax: Syntax::Sima.name().to_owned(),
        origin: "decompiled".to_owned(),
        path: None,
        owner: owner_hex.clone(),
        partial: None,
        text,
        tokens,
        map,
        diagnostics,
        version: version.to_owned(),
        annotations: applied,
    })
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
    own: u32,
    scope: Option<Scope>,
    object: Option<u32>,
    semiglobal: Option<u32>,
    owner: Option<String>,
}

impl Targets {
    /// The group a reference in `scope` reaches from the tree shown.
    fn group(&self, scope: Option<Scope>) -> Option<u32> {
        match scope {
            Some(Scope::Global) => Some(plumb_db::GLOBAL_GROUP),
            Some(Scope::Semiglobal) => self.semiglobal,
            Some(Scope::Private) | None => match self.scope {
                Some(Scope::Private) | None => Some(self.own),
                _ => self.object,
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
                    (Some(owner), true) => format!("plumb:tree/{group:X}/{instance:X}?owner={owner}"),
                    _ => format!("plumb:tree/{group:X}/{instance:X}"),
                }
            }
            Ref::Bcon { scope, instance, entry } => {
                let group = self.group(*scope)?;
                match entry {
                    Some(e) => format!("plumb:BCON/{group:X}/{instance:X}#{e}"),
                    None => format!("plumb:BCON/{group:X}/{instance:X}"),
                }
            }
            Ref::String { scope, table, index } => {
                let group = self.group(Some(*scope))?;
                format!("plumb:STR#/{group:X}/{table:X}#{index}")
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
}

impl Reach {
    /// `key` is a BHAV key or `plumb:tree/<group>/<instance>`; `owner` a group in hex.
    pub fn new(index: &Index, groups: &plumb_db::Groups, key: &str, owner: Option<&str>) -> Result<Self> {
        let key = key.replacen("plumb:tree/", "plumb:BHAV/", 1);
        let query = parse_key(&key)?;
        if query.type_id != TypeId::BHAV {
            bail!(BadRequest(format!("{query} is not a tree")));
        }
        let Some(winner) = index.winner_of(&query)? else {
            bail!(NotFound(format!("{query} is not loaded")));
        };
        let instance = query.instance;
        let scope = Scope::of_tree(instance);
        let tree_group = query.scope();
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
        let semiglobal = match scope {
            Some(Scope::Semiglobal) => Some(tree_group),
            _ => owner.and_then(|o| groups.semiglobal_of(o)),
        };
        let users: Vec<i64> = match (scope, owner) {
            (Some(Scope::Semiglobal), None) => groups.users(tree_group).to_vec(),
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
        })
    }

    /// The decompiler's view of the program around the tree, over `view` of [`Self::scopes`].
    pub fn env<'a>(&self, view: &'a plumb_db::GroupView, symbols: &PackageSymbols) -> OwnerEnv<'a> {
        let names = match self.owner {
            Some(o) => symbols.for_object(group(o)),
            None => symbols.for_tree(group(self.tree_group), self.instance),
        };
        let semiglobal = self.semiglobal.map(group);
        OwnerEnv {
            resources: view,
            names,
            frame: Frame::new(),
            object: self.owner.map(group),
            semiglobal,
            yields: RefCell::new(HashMap::new()),
            users: self
                .users
                .iter()
                .map(|&u| OwnerEnv::new(view, Some(group(u)), semiglobal))
                .collect(),
            agreed: RefCell::new(HashMap::new()),
            summaries: RefCell::new(HashMap::new()),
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn group(g: i64) -> u32 {
    u32::try_from(g).unwrap_or(u32::MAX)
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
/// private calls resolve to what every one of `users` agrees on, or stay unresolved.
pub(crate) struct OwnerEnv<'a> {
    resources: &'a dyn Resources,
    names: Symbols,
    frame: Frame,
    object: Option<u32>,
    semiglobal: Option<u32>,
    yields: RefCell<HashMap<u16, Option<bool>>>,
    /// The objects running a shared tree read with no owner, each as its own owner.
    users: Vec<OwnerEnv<'a>>,
    agreed: RefCell<HashMap<u16, Agreement>>,
    /// What each reached tree does, from its call graph; `None` when unknown.
    summaries: RefCell<HashMap<u16, Option<Summary>>>,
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

impl<'a> OwnerEnv<'a> {
    fn new(resources: &'a dyn Resources, object: Option<u32>, semiglobal: Option<u32>) -> Self {
        Self {
            resources,
            names: Symbols::default(),
            frame: Frame::new(),
            object,
            semiglobal,
            yields: RefCell::new(HashMap::new()),
            users: Vec::new(),
            agreed: RefCell::new(HashMap::new()),
            summaries: RefCell::new(HashMap::new()),
        }
    }

    /// What running `tree` does, for this owner or, read for all users, for every one of them.
    pub fn summary(&self, tree: u16) -> Option<Summary> {
        if self.for_users(tree) {
            let all: Option<Vec<Summary>> = self.users.iter().map(|u| u.summary(tree)).collect();
            return all?.into_iter().reduce(union);
        }
        if let Some(known) = self.summaries.borrow().get(&tree) {
            return known.clone();
        }
        let found =
            simantics_ir::summary::reachable(tree, &|t| self.callee(t), &|t| self.callee_args(t), SUMMARY_TREES);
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

    /// Whether a call is read for all users rather than for one owner.
    fn for_users(&self, tree: u16) -> bool {
        self.object.is_none() && !self.users.is_empty() && Scope::of_tree(tree as u32) == Some(Scope::Private)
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
                    if self.object.is_some() || Scope::of_tree(u32::from(tree)) == Some(Scope::Global) =>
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
                ..diagnostic("info", code, message)
            });
        }
        out
    }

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
        if self.for_users(tree) {
            return match self.agreement(tree) {
                Agreement::Missing => None,
                Agreement::Agreed { yields, .. } | Agreement::Divergent { yields, .. } => yields,
            };
        }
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

/// More trees than this in a call graph leave a call's summary unknown.
const SUMMARY_TREES: usize = 2000;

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

impl Env for OwnerEnv<'_> {
    fn context(&self) -> Context<'_> {
        Context {
            symbols: &self.names,
            frame: &self.frame,
        }
    }

    fn callee_args(&self, tree: u16) -> Option<u8> {
        if self.for_users(tree) {
            return match self.agreement(tree) {
                Agreement::Agreed { args, .. } => Some(args),
                _ => None,
            };
        }
        self.callee(tree).map(|b| b.arg_count)
    }

    fn callee_name(&self, tree: u16) -> Option<String> {
        if self.for_users(tree) {
            return match self.agreement(tree) {
                Agreement::Agreed { name, .. } => function_name(&name),
                _ => None,
            };
        }
        self.callee(tree)?;
        self.names
            .tree_identifier(tree)
            .filter(|id| function_name(id).as_deref() == Some(id.as_str()))
    }

    fn callee_yields(&self, tree: u16) -> Option<bool> {
        self.tree_yields(tree)
    }

    fn callee_summary(&self, tree: u16) -> Option<simantics_ir::dataflow::CallSummary> {
        self.summary(tree).map(|s| s.call())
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
