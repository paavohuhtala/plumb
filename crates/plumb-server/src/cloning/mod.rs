//! Object cloning as `plumb-api` answers: a folder's lineage, and plans to clone an object, fork
//! parts of a clone or override, and revert them. The HTTP routes, the MCP tools and the `plumb`
//! commands (`clone`, `fork`, `revert`, `resource lineage`) all answer from here, over
//! `plumb_source::workshop`. Design: `docs/object-cloning.md`.
//!
//! A plan lists the files it creates, replaces and deletes in one source tree, and is applied
//! unless it is a dry run: all of its files are checked first, and a write that fails puts back
//! the files already written.

pub mod http;
pub(crate) mod mcp;
#[cfg(test)]
mod tests;
pub mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result, anyhow, bail};
use plumb_api as api;
use plumb_core::install::{find_uc_packs, packages_in_scan_order};
use plumb_core::{Package, ResourceKey};
use plumb_source::workshop::{self, Base, CloneOptions, GuidSource, RevertTarget, TakenGuids};
use plumb_source::{
    ColourOptions, Diagnostic, GROUP_FILE, MANIFEST, PackageSymbols, Recolors, SourceTree, inherit, read_group_file,
};

use crate::cache::lock;
use crate::workspace::{BadRequest, Setup};

/// Refuses the paths a plan must not write.
type Check<'a> = Box<dyn Fn(&Path) -> Result<()> + 'a>;

/// The MCP tools that write source trees, each the `plumb` command of the same name. They have
/// no `plumb resource` command, since those only read.
pub const WRITE_TOOLS: [&str; 3] = ["clone", "fork", "revert"];

/// The install a request works against, and the rule for the folders it may write: `check` is
/// asked about every path the plan writes or deletes, and refuses the game's user folder.
pub struct Env<'a> {
    pub setup: &'a Setup,
    check: Check<'a>,
}

impl<'a> Env<'a> {
    /// With `check` refusing the paths that must not be written.
    pub fn new(setup: &'a Setup, check: impl Fn(&Path) -> Result<()> + 'a) -> Self {
        Self {
            setup,
            check: Box::new(check),
        }
    }

    /// With the daemon's rule: nothing in the install's user folder, nor the game's folder in
    /// the system's Documents.
    pub fn daemon(setup: &'a Setup) -> Self {
        Self::new(setup, move |path| refuse_user_folder(setup, path))
    }
}

/// Refuses `path` when it lies in the game's user folder in Documents, which Plumb only reads:
/// the setup's `user_dir`, and any `EA Games\The Sims 2…` folder in the system's Documents.
fn refuse_user_folder(setup: &Setup, path: &Path) -> Result<()> {
    let mut folders: Vec<PathBuf> = setup.user_dir.iter().cloned().collect();
    if let Some(documents) = dirs::document_dir()
        && let Ok(entries) = std::fs::read_dir(documents.join("EA Games"))
    {
        folders.extend(
            entries
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("the sims 2"))
                .map(|e| e.path()),
        );
    }
    let resolved = resolve(path)?;
    for folder in folders {
        if within(&resolved, &resolve(&folder)?) {
            bail!(BadRequest(format!(
                "{} is in the game's user folder {}, which Plumb only reads",
                path.display(),
                folder.display()
            )));
        }
    }
    Ok(())
}

/// `path` as the file system sees it: absolute, with the deepest part that exists canonicalized.
fn resolve(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).with_context(|| format!("resolving {}", path.display()))?;
    let mut existing = absolute.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(mut resolved) = existing.canonicalize() {
            resolved.extend(rest.iter().rev());
            return Ok(resolved);
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return Ok(absolute),
        }
    }
}

/// Whether the resolved `path` is `root` or in it, without case on Windows.
fn within(path: &Path, root: &Path) -> bool {
    let key = |c: std::path::Component| {
        let text = c.as_os_str().to_string_lossy().replace("\\\\?\\", "");
        if cfg!(windows) { text.to_lowercase() } else { text }
    };
    let mut components = path.components();
    root.components()
        .all(|r| components.next().is_some_and(|p| key(p) == key(r)))
}

// The game ---------------------------------------------------------------------------------

/// The newest pack's `objects.package`, the only copy the game reads.
pub fn objects_package(game_dir: &Path) -> Result<PathBuf> {
    find_uc_packs(game_dir)
        .into_iter()
        .rev()
        .map(|p| p.data_dir.join("Res/Objects/objects.package"))
        .find(|p| p.is_file())
        .context("no objects.package found under the game folder")
}

/// The game's objects.package and colour options, which the workshop works against.
struct Loaded {
    package: Package,
    colours: ColourOptions,
}

/// The last install loaded: reading the colour options takes a while.
static LOADED: Mutex<Option<(PathBuf, Arc<Loaded>)>> = Mutex::new(None);

fn loaded(game_dir: &Path) -> Result<Arc<Loaded>> {
    let mut cached = lock(&LOADED);
    if let Some((dir, loaded)) = cached.as_ref()
        && dir == game_dir
    {
        return Ok(loaded.clone());
    }
    let package = Package::open(objects_package(game_dir)?)?;
    let colours = workshop::colour_options(game_dir)?;
    let loaded = Arc::new(Loaded { package, colours });
    *cached = Some((game_dir.to_owned(), loaded.clone()));
    Ok(loaded)
}

/// Runs `f` with the workshop's game: the install's objects.package, its names and colour options.
fn with_game<T>(env: &Env, f: impl FnOnce(&workshop::Game) -> Result<T>) -> Result<T> {
    let loaded = loaded(&env.setup.game_dir)?;
    let symbols = PackageSymbols::new(&loaded.package);
    let game = workshop::Game {
        package: &loaded.package,
        symbols: &symbols,
        colours: &loaded.colours,
        sima: Some(&sima_source::Compiler),
    };
    f(&game)
}

/// The GUIDs in use: the game's, and user content's with each object's filename, from the index.
/// Packages in Downloads the index doesn't hold as they are now are read, and without an index
/// all of them are. The workshop checks the game's objects.package itself.
struct InstallGuids<'a>(&'a Setup);

impl GuidSource for InstallGuids<'_> {
    fn taken_guids(&self) -> Result<TakenGuids> {
        let downloads = self.0.user_dir.as_ref().map(|d| d.join("Downloads"));
        let downloads = downloads
            .filter(|d| d.is_dir())
            .map_or_else(Vec::new, |d| packages_in_scan_order(&d, &[]));
        let indexed = self.0.paths.open().and_then(|index| {
            let taken = index.taken_guids()?;
            let unread = index.unindexed(&downloads)?;
            Ok((taken, unread))
        });
        let (mut taken, unread) = indexed.unwrap_or_else(|_| (TakenGuids::default(), downloads));
        for path in unread {
            if let Ok(package) = Package::open(&path) {
                taken.insert_objds(&package, false);
            }
        }
        Ok(taken)
    }
}

/// A workshop refusal as a request error: the caller's, except a read or build that failed.
fn refused(e: workshop::Error) -> anyhow::Error {
    match e {
        workshop::Error::Source(e) => e,
        workshop::Error::Ambiguous { matches, .. } => {
            let mut message = format!(
                "{} objects match; be more specific, pass group or plumb:object/<guid>:",
                matches.len()
            );
            for o in matches.iter().take(30) {
                message.push_str(&format!(
                    "\n  0x{:08X} group 0x{:08X}  {}",
                    o.guid,
                    o.group,
                    o.titles.join(" / ")
                ));
            }
            if matches.len() > 30 {
                message.push_str(&format!("\n  … and {} more", matches.len() - 30));
            }
            anyhow!(BadRequest(message))
        }
        e => anyhow!(BadRequest(e.to_string())),
    }
}

fn bad(message: impl Into<String>) -> BadRequest {
    BadRequest(message.into())
}

// Source trees -----------------------------------------------------------------------------

/// The source tree `path` is in (the nearest folder above with a `package.toml`), and `path`
/// relative to it with `/` separators, and a trailing `/` for a folder.
fn tree_root(path: &Path) -> Option<(PathBuf, String)> {
    let path = std::path::absolute(path).ok()?;
    let root = path.ancestors().find(|d| d.join(MANIFEST).is_file())?;
    let rel = path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let rel = if path.is_dir() && !rel.is_empty() {
        format!("{rel}/")
    } else {
        rel
    };
    Some((root.to_path_buf(), rel))
}

fn not_in_a_tree(path: &Path) -> anyhow::Error {
    anyhow!(bad(format!(
        "{} is not in a source tree (no {MANIFEST} above it)",
        path.display()
    )))
}

/// The group folders of `tree` under `prefix` that inherit.
fn inheriting_folders(tree: &SourceTree, prefix: &str) -> Vec<String> {
    tree.files
        .iter()
        .filter(|(p, _)| p.starts_with(prefix))
        .filter_map(|(p, d)| {
            let folder = p
                .strip_suffix(GROUP_FILE)
                .filter(|f| f.is_empty() || f.ends_with('/'))?;
            matches!(read_group_file(p, d), Ok((_, Some(_)))).then(|| folder.to_owned())
        })
        .collect()
}

fn root_string(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

// Lineage ----------------------------------------------------------------------------------

/// What the group folder `request.folder` inherits, forks and adds. A tree's root, or a folder
/// without a `group.toml`, stands for the one folder that inherits under it.
pub fn lineage(env: &Env, request: &api::LineageRequest) -> Result<api::Lineage> {
    let path = Path::new(&request.folder);
    let (root, rel) = tree_root(path).ok_or_else(|| not_in_a_tree(path))?;
    let tree = SourceTree::read(&root)?;
    let folder = match tree.files.contains_key(&format!("{rel}{GROUP_FILE}")) && !rel.is_empty() {
        true => rel,
        false => {
            let mut found = inheriting_folders(&tree, &rel);
            match found.len() {
                0 => bail!(bad(format!("{} holds no folder that inherits", request.folder))),
                1 => found.remove(0),
                _ => bail!(bad(format!(
                    "{} holds several folders that inherit; name one: {}",
                    request.folder,
                    found.join(", ")
                ))),
            }
        }
    };
    with_game(env, |game| {
        let opened = inherit::open_folder(&tree, &folder, game.symbols, Some(game.colours), game.sima)
            .map_err(|e| anyhow!(bad(format!("{e:#}"))))?;
        Ok(lineage_api(&root, &opened.lineage(&tree, game.symbols)))
    })
}

fn key_text(key: &ResourceKey) -> String {
    let mut text = format!("{}/{:08X}/{:X}", key.type_id.name(), key.group, key.instance);
    if key.resource != 0 {
        text.push_str(&format!("/{:08X}", key.resource));
    }
    text
}

fn diagnostics(found: &[Diagnostic]) -> Vec<api::TreeDiagnostic> {
    found
        .iter()
        .map(|d| api::TreeDiagnostic {
            file: d.file.clone(),
            message: match &d.at {
                Some(at) => format!("{}:{}: {}", at.line, at.column, d.message),
                None => d.message.clone(),
            },
        })
        .collect()
}

fn lineage_api(root: &Path, l: &inherit::Lineage) -> api::Lineage {
    use inherit::PartStatus as S;
    let hex = |h: &[u8; 16]| plumb_core::hash::to_hex(h);
    let status = |s| match s {
        S::Inherited => api::PartStatus::Inherited,
        S::Forked => api::PartStatus::Forked,
        S::Added => api::PartStatus::Added,
    };
    let count = |s| u32::try_from(l.with_status(s).count()).unwrap_or(u32::MAX);
    let (base_kind, base) = match l.base {
        inherit::Base::Object(guid) => (api::BaseKind::Object, guid),
        inherit::Base::Group(group) => (api::BaseKind::Group, group),
    };
    api::Lineage {
        root: root_string(root),
        folder: l.folder.clone(),
        group: l.group,
        base_kind,
        base,
        base_group: l.base_group,
        is_override: l.is_override,
        tiles: l
            .tiles
            .iter()
            .map(|t| api::LineageTile {
                instance: t.instance,
                base_guid: t.base_guid,
                base_name: t.base_name.clone(),
                guid: t.own.as_ref().map(|o| o.0),
                name: t.own.as_ref().map(|o| o.1.clone()),
            })
            .collect(),
        parts: l
            .parts
            .iter()
            .map(|p| api::LineagePart {
                key: key_text(&p.key),
                status: status(p.status),
                file: p.file.clone(),
                base_key: p.base.map(|b| format!("plumb:{}", key_text(&b.key))),
                base_hash: p.base.map(|b| hex(&b.hash)),
                forked_from: p.forked_from.clone(),
                fork_hash: p.fork_hash.clone(),
                drift: p.drift,
                same: p.same,
            })
            .collect(),
        inherited: count(S::Inherited),
        forked: count(S::Forked),
        added: count(S::Added),
        drifted: u32::try_from(l.drifted().count()).unwrap_or(u32::MAX),
        base_guid_refs: l
            .base_guid_refs
            .iter()
            .map(|r| api::BaseGuidRef {
                key: key_text(&r.key),
                file: r.file.clone(),
                node: u32::from(r.node),
                guid: r.guid,
            })
            .collect(),
        library: l.library.as_ref().map(|lib| api::LineageLibrary {
            group: lib.group,
            name: lib.name.clone(),
        }),
        builds: l.builds,
        diagnostics: diagnostics(&l.diagnostics),
    }
}

// Plans ------------------------------------------------------------------------------------

/// The files a plan creates, replaces and deletes under a root.
#[derive(Debug, Default)]
struct Changes {
    write: BTreeMap<String, Vec<u8>>,
    delete: BTreeSet<String>,
}

impl Changes {
    /// The changes as the API lists them, a file already holding its contents left out.
    fn files(&self, root: &Path) -> Vec<api::FileChange> {
        let mut files = Vec::new();
        for (path, data) in &self.write {
            let old = std::fs::read(root.join(path)).ok();
            if old.as_deref() == Some(data) {
                continue;
            }
            let text = std::str::from_utf8(data).ok();
            let diff = match (&old, text) {
                (Some(old), Some(new)) => std::str::from_utf8(old).ok().map(|old| line_diff(old, new)),
                _ => None,
            };
            files.push(api::FileChange {
                path: path.clone(),
                action: if old.is_some() {
                    api::FileAction::Replace
                } else {
                    api::FileAction::Create
                },
                text: text.map(str::to_owned),
                diff,
                bytes: u32::try_from(data.len()).unwrap_or(u32::MAX),
            });
        }
        for path in &self.delete {
            files.push(api::FileChange {
                path: path.clone(),
                action: api::FileAction::Delete,
                text: None,
                diff: None,
                bytes: 0,
            });
        }
        files
    }

    /// Writes and deletes the files under `root`. Every path is checked before the first
    /// change, and when one fails the files already changed are put back.
    fn apply(&self, env: &Env, root: &Path) -> Result<()> {
        let paths = self.write.keys().chain(&self.delete);
        for path in paths {
            (env.check)(&root.join(path))?;
        }
        let mut undo: Vec<Undo> = Vec::new();
        let result = self.apply_logged(root, &mut undo);
        if result.is_err() {
            for step in undo.into_iter().rev() {
                match step {
                    Undo::Remove(path) => {
                        let _ = std::fs::remove_file(path);
                    }
                    Undo::RemoveDir(path) => {
                        let _ = std::fs::remove_dir(path);
                    }
                    Undo::Restore(path, data) => {
                        let _ = std::fs::write(path, data);
                    }
                }
            }
        }
        result
    }

    fn apply_logged(&self, root: &Path, undo: &mut Vec<Undo>) -> Result<()> {
        for (path, data) in &self.write {
            let file = root.join(path);
            if let Some(parent) = file.parent() {
                let missing: Vec<&Path> = parent.ancestors().take_while(|d| !d.exists()).collect();
                std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
                undo.extend(missing.into_iter().map(|d| Undo::RemoveDir(d.to_owned())));
            }
            undo.push(match std::fs::read(&file) {
                Ok(old) => Undo::Restore(file.clone(), old),
                Err(_) => Undo::Remove(file.clone()),
            });
            std::fs::write(&file, data).with_context(|| format!("writing {}", file.display()))?;
        }
        for path in &self.delete {
            let file = root.join(path);
            let old = std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            std::fs::remove_file(&file).with_context(|| format!("deleting {}", file.display()))?;
            undo.push(Undo::Restore(file, old));
        }
        Ok(())
    }
}

enum Undo {
    Remove(PathBuf),
    RemoveDir(PathBuf),
    Restore(PathBuf, Vec<u8>),
}

/// The lines `old` and `new` differ in: what the first and last differing lines span, removed
/// lines with `-` and added with `+`, after the line they start at in each.
fn line_diff(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rest = a.len().min(b.len()) - prefix;
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(rest)
        .take_while(|(x, y)| x == y)
        .count();
    let (removed, added) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut out = format!(
        "@@ -{},{} +{},{} @@\n",
        prefix + 1,
        removed.len(),
        prefix + 1,
        added.len()
    );
    for line in removed {
        out.push_str(&format!("-{line}\n"));
    }
    for line in added {
        out.push_str(&format!("+{line}\n"));
    }
    out
}

fn fixed_hex(text: &str, what: &str) -> Result<u32> {
    api::parse_group(what, text).map_err(|e| anyhow!(e))
}

/// A new object that inherits from `request.base`, written as the source tree `request.out`.
pub fn plan_clone(env: &Env, request: &api::CloneRequest) -> Result<api::ClonePlan> {
    let out = PathBuf::from(&request.out);
    (env.check)(&out)?;
    if out.read_dir().is_ok_and(|mut d| d.next().is_some()) {
        bail!(bad(format!("{} is not empty", out.display())));
    }
    let guid = request.guid.as_deref().map(|g| fixed_hex("GUID", g)).transpose()?;
    let group = request.group.as_deref().map(|g| fixed_hex("group", g)).transpose()?;
    let recolors = match request.recolors {
        api::RecolorsChoice::All => Recolors::All,
        api::RecolorsChoice::Default => Recolors::Default,
        api::RecolorsChoice::None => Recolors::None,
    };
    let base_tree;
    let base = if let Some(guid) = request.base.strip_prefix("plumb:object/") {
        Base::Guid(fixed_hex("GUID", guid)?)
    } else if Path::new(&request.base).join(MANIFEST).is_file() {
        base_tree = SourceTree::read(Path::new(&request.base))?;
        Base::Tree(&base_tree)
    } else {
        Base::Named {
            query: &request.base,
            group,
        }
    };
    let options = CloneOptions {
        base,
        name: &request.name,
        description: request.description.as_deref(),
        guid,
        recolors,
        deep: request.deep,
    };
    let made = with_game(env, |game| {
        workshop::clone(game, &options, &InstallGuids(env.setup)).map_err(refused)
    })?;
    let changes = Changes {
        write: made.cloned.tree.files.clone(),
        delete: BTreeSet::new(),
    };
    let plan = api::ClonePlan {
        root: root_string(&out),
        files: changes.files(&out),
        base_group: made.base_group,
        tiles: made
            .tiles
            .iter()
            .map(|t| api::ClonedTile {
                instance: t.base.instance,
                base_guid: t.base.guid,
                guid: t.guid,
                name: t.name.clone(),
            })
            .collect(),
        inherited: u32::try_from(made.report.inherited).unwrap_or(u32::MAX),
        recolors: u32::try_from(made.report.recolored).unwrap_or(u32::MAX),
        diagnostics: diagnostics(&made.report.warnings),
        applied: !request.dry_run,
    };
    if !request.dry_run {
        changes.apply(env, &out)?;
    }
    Ok(plan)
}

/// Where `folder` is as a fork or a revert takes it: the tree it is in, which need not exist yet
/// if `folder` is to be one, and the path in it.
struct Located {
    root: PathBuf,
    rel: String,
    tree: SourceTree,
}

impl Located {
    fn of(folder: &Path, may_be_new: bool) -> Result<Self> {
        if let Some((root, rel)) = tree_root(folder) {
            let tree = SourceTree::read(&root)?;
            return Ok(Self { root, rel, tree });
        }
        let empty = folder.read_dir().map_or(!folder.exists(), |mut d| d.next().is_none());
        if may_be_new && empty {
            let root = std::path::absolute(folder)?;
            return Ok(Self {
                root,
                rel: String::new(),
                tree: SourceTree::default(),
            });
        }
        Err(not_in_a_tree(folder))
    }
}

/// Forks `request.resources` of the folder `request.folder`: the parts of a clone or override
/// that inherit, as files to edit. In a tree's root, which may be new, full keys fork the
/// game's resources into folders that override their groups.
pub fn plan_fork(env: &Env, request: &api::ForkRequest) -> Result<api::Plan> {
    let located = Located::of(Path::new(&request.folder), true)?;
    let Located { root, rel, tree } = &located;
    (env.check)(root)?;
    let in_folder = !rel.is_empty() && tree.files.contains_key(&format!("{rel}{GROUP_FILE}"));
    let (forked, parts) = if in_folder {
        let forked = with_game(env, |game| {
            workshop::fork(
                game,
                tree,
                rel,
                &request.resources,
                request.all,
                &InstallGuids(env.setup),
            )
            .map_err(refused)
        })?;
        let parts = forked
            .keys
            .iter()
            .map(|k| inherit::resource_token(k.type_id, k.instance))
            .collect();
        (forked, parts)
    } else {
        if request.all {
            bail!(bad(
                "all forks the parts of a clone or override; name a folder that inherits"
            ));
        }
        if request.resources.is_empty() {
            bail!(bad("name the resources to fork"));
        }
        let keys: Vec<ResourceKey> = request
            .resources
            .iter()
            .map(|r| {
                inherit::parse_key(r).ok_or_else(|| {
                    anyhow!(bad(format!(
                        "{r:?} is not TYPE/GROUP/INSTANCE, and the folder is no group folder"
                    )))
                })
            })
            .collect::<Result<_>>()?;
        let forked = with_game(env, |game| workshop::fork_keys(game, tree, &keys).map_err(refused))?;
        let parts = forked.keys.iter().map(key_text).collect();
        (forked, parts)
    };
    let changes = Changes {
        write: forked.files,
        delete: BTreeSet::new(),
    };
    let plan = api::Plan {
        root: root_string(root),
        files: changes.files(root),
        parts,
        diagnostics: Vec::new(),
        applied: !request.dry_run && !changes.write.is_empty(),
    };
    if plan.applied {
        changes.apply(env, root)?;
    }
    Ok(plan)
}

/// Drops the tree's copy of `request.paths`, files of one source tree or with `request.folder`
/// parts of it, so they are inherited again or the game's applies again.
pub fn plan_revert(env: &Env, request: &api::RevertRequest) -> Result<api::Plan> {
    if request.paths.is_empty() {
        bail!(bad("name the files or parts to revert"));
    }
    let mut located: Option<Located> = None;
    let mut targets: Vec<(String, Option<String>)> = Vec::new();
    for target in &request.paths {
        let (at, part) = match &request.folder {
            Some(folder) if !Path::new(target).is_file() => (Path::new(folder), Some(target.clone())),
            _ => (Path::new(target.as_str()), None),
        };
        let here = Located::of(at, false)?;
        if let Some(first) = &located
            && first.root != here.root
        {
            bail!(bad(format!(
                "{} and {} are in different source trees; revert one tree at a time",
                first.root.display(),
                here.root.display()
            )));
        }
        targets.push((here.rel.clone(), part));
        located.get_or_insert(here);
    }
    let Some(Located { root, tree, .. }) = located else {
        unreachable!("a target was given");
    };
    let mut write = BTreeMap::new();
    let mut delete = BTreeSet::new();
    let mut parts = Vec::new();
    with_game(env, |game| {
        for (path, part) in &targets {
            let target = match part {
                Some(part) => RevertTarget::Part { folder: path, part },
                None => RevertTarget::File(path),
            };
            let reverted = workshop::revert(game, &tree, target).map_err(refused)?;
            write.extend(reverted.write);
            delete.extend(reverted.delete);
            parts.extend(reverted.reverted);
        }
        Ok(())
    })?;
    let changes = Changes { write, delete };
    let plan = api::Plan {
        root: root_string(&root),
        files: changes.files(&root),
        parts,
        diagnostics: Vec::new(),
        applied: !request.dry_run,
    };
    if !request.dry_run {
        changes.apply(env, &root)?;
    }
    Ok(plan)
}
