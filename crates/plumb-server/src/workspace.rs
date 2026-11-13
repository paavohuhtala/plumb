//! The query layer every client shares: the daemon's routes, its MCP tools and the CLI without
//! a daemon all answer through these functions.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock, TryLockError};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_db::{
    Copy, Derivation, Diffed, Groups, Index, IndexPaths, KeyQuery, Layer, OverrideSummary, PackageRow, Role, Totals,
    Updated, history, scan_install, scan_user,
};
use plumb_resources::str::DEFAULT_LANGUAGE;
use tokio::sync::broadcast;

use crate::cache::{Cached, lock};
use crate::catalog::Catalog;

/// The install a daemon serves.
#[derive(Debug, Clone)]
pub struct Setup {
    pub game_dir: PathBuf,
    pub user_dir: Option<PathBuf>,
    pub paths: IndexPaths,
    /// The language the game plays in, if the install records one.
    pub game_language: Option<u8>,
    /// The languages strings are searchable in besides US English.
    pub languages: Vec<u8>,
    /// Annotation folders in reading order; edits go to the first.
    pub annotations: Vec<PathBuf>,
    /// Library folders in precedence order; edits go to the first.
    pub library: Vec<PathBuf>,
    /// The command line files open with, `{path}` and `{line}` replaced; the system's handler
    /// without one.
    pub editor: Option<String>,
    /// Where working copies of neighbourhoods are kept; none, and saves can't be copied.
    pub saves_dir: Option<PathBuf>,
}

/// Field changes listed per copy or version.
pub const MAX_FIELDS: usize = 40;

/// What the daemon holds: the install, a pool of index connections, the indexes' package lists
/// and the event channel.
pub struct Workspace {
    pub setup: Setup,
    /// Index connections, each with the generation it was opened in.
    pool: Mutex<Vec<(u64, Index)>>,
    /// Goes up with every index update; what was computed from an older one is stale.
    generation: AtomicU64,
    packages: Cached<Vec<PackageRow>>,
    catalog: Cached<Catalog>,
    groups: Cached<Groups>,
    pub(crate) mmats: Cached<crate::colours::ByObject>,
    pub(crate) models: Cached<crate::model::Built>,
    pub(crate) mod_copies: Cached<crate::mods::Copies>,
    pub(crate) thumbnail_seeds: Cached<crate::thumbnail::Seeds>,
    pub(crate) patterns: Cached<crate::patterns::Patterns>,
    /// The temps each shared tree returns results in, over the whole load order.
    results: Cached<sima_program::Results>,
    libraries: Cached<Vec<api::LibrarySummary>>,
    types: Cached<Vec<api::ResourceType>>,
    info: RwLock<(Option<api::IndexInfo>, Option<api::IndexInfo>)>,
    indexing: AtomicUsize,
    /// Held while the indexes are refreshed, so one refresh runs at a time.
    pub(crate) refreshing: Mutex<()>,
    pub events: broadcast::Sender<api::Event>,
    /// The process IDs of the running games with the debugger plugin, as the watcher last saw them.
    game_processes: Mutex<Vec<u32>>,
    /// The MCP sessions, which announce themselves on their own channel.
    pub agents: crate::agents::Agents,
    pub annotations: crate::annotations::Store,
    pub library: crate::library::Store,
    source_cache: crate::source::SourceCache,
    /// The neighbourhoods, read in place.
    pub saves: crate::saves::Saves,
    object_names: Cached<crate::saves::ObjectNames>,
}

impl Workspace {
    /// Creates empty indexes where there are none. One of another version stays until the
    /// refresh rebuilds it, and reads of it fail meanwhile.
    pub fn new(setup: Setup) -> Result<Self> {
        Index::create_if_missing(&setup.paths.game)?;
        if let Some(user) = &setup.paths.user {
            Index::create_if_missing(user)?;
        }
        let annotations = crate::annotations::Store::new(setup.annotations.clone());
        let library = crate::library::Store::new(setup.library.clone());
        let saves = crate::saves::Saves::new(&setup.game_dir, setup.user_dir.as_deref(), setup.saves_dir.as_deref());
        let ws = Self {
            saves,
            object_names: Cached::default(),
            setup,
            pool: Mutex::new(Vec::new()),
            generation: AtomicU64::new(0),
            packages: Cached::default(),
            catalog: Cached::default(),
            groups: Cached::default(),
            mmats: Cached::default(),
            models: Cached::default(),
            mod_copies: Cached::default(),
            thumbnail_seeds: Cached::default(),
            patterns: Cached::default(),
            results: Cached::default(),
            libraries: Cached::default(),
            types: Cached::default(),
            info: RwLock::new((None, None)),
            indexing: AtomicUsize::new(0),
            refreshing: Mutex::new(()),
            events: broadcast::channel(64).0,
            game_processes: Mutex::new(Vec::new()),
            agents: crate::agents::Agents::default(),
            annotations,
            library,
            source_cache: crate::source::SourceCache::default(),
        };
        ws.refresh_info()?;
        Ok(ws)
    }

    /// Where annotations and declarations are written.
    pub fn stores(&self) -> crate::annotations::Stores<'_> {
        crate::annotations::Stores {
            annotations: &self.annotations,
            library: &self.library,
            generation: self.generation(),
        }
    }

    /// What tree sources are read with besides the indexes.
    pub fn sources(&self) -> crate::source::Sources<'_> {
        let generation = self.generation();
        crate::source::Sources {
            annotations: &self.annotations,
            library: &self.library,
            cache: &self.source_cache,
            generation,
            results: self.results.peek(generation),
        }
    }

    /// The temps every shared tree returns results in, computed over every live BHAV.
    fn compute_results(&self) -> Result<Arc<sima_program::Results>> {
        let groups = self.groups()?;
        self.results.get_or_try_init(self.generation(), || {
            self.with_index(|index| {
                let view = index.type_view(TypeId::BHAV)?;
                let semiglobal_of = |g: u32| groups.semiglobal_of(i64::from(g)).and_then(|s| u32::try_from(s).ok());
                Ok(sima_program::Results::new(&view, None, &semiglobal_of))
            })
        })
    }

    /// The index generation: it goes up with every index update.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Runs `f` on a snapshot of the indexes, on a read-only connection from the pool. A
    /// connection opened before an index update (which may predate the user-content index)
    /// isn't returned to it.
    pub fn with_index<T>(&self, f: impl FnOnce(&Index) -> Result<T>) -> Result<T> {
        let generation = self.generation();
        let pooled = lock(&self.pool).pop().filter(|(g, _)| *g == generation);
        let index = match pooled {
            Some((_, index)) => index,
            None => self.setup.paths.open()?,
        };
        let out = index.read(f);
        index.close_packages();
        if self.generation() == generation {
            lock(&self.pool).push((generation, index));
        }
        out
    }

    /// The packages of both indexes, read once per index update.
    pub fn package_rows(&self) -> Result<Arc<Vec<PackageRow>>> {
        self.packages
            .get_or_try_init(self.generation(), || self.with_index(|index| index.packages()))
    }

    /// The objects and libraries catalog listings are computed from, read once per index
    /// update.
    pub fn catalog(&self) -> Result<Arc<Catalog>> {
        self.catalog
            .get_or_try_init(self.generation(), || self.with_index(Catalog::read))
    }

    /// Object names by GUID for the save views, read once per index update.
    pub fn object_names(&self) -> Result<Arc<crate::saves::ObjectNames>> {
        let catalog = self.catalog()?;
        self.object_names
            .get_or_try_init(self.generation(), || Ok(catalog.names_by_guid()))
    }

    /// The languages the loaded objects' catalog strings are translated into, US English first.
    pub fn languages(&self) -> Result<api::Languages> {
        let catalog = self.catalog()?;
        let mut ids: Vec<u8> = catalog.translated.keys().copied().collect();
        ids.retain(|&l| l != DEFAULT_LANGUAGE);
        ids.sort();
        ids.insert(0, DEFAULT_LANGUAGE);
        let languages = ids
            .into_iter()
            .filter_map(|id| {
                let (name, native) = crate::language::names(id)?;
                Some(api::Language {
                    id,
                    code: crate::language::code(id),
                    name: name.to_owned(),
                    native: native.to_owned(),
                    indexed: id == DEFAULT_LANGUAGE || self.setup.languages.contains(&id),
                    tables: match id {
                        DEFAULT_LANGUAGE => catalog.count() as u32,
                        _ => catalog.translated.get(&id).copied().unwrap_or(0),
                    },
                })
            })
            .collect();
        Ok(api::Languages {
            game: self.setup.game_language.map(crate::language::code),
            languages,
        })
    }

    /// Which groups use which libraries, read once per index update.
    pub fn groups(&self) -> Result<Arc<Groups>> {
        self.groups
            .get_or_try_init(self.generation(), || self.with_index(|index| index.groups()))
    }

    /// The semi-global libraries and the global group, read once per index update.
    pub fn libraries(&self) -> Result<Arc<Vec<api::LibrarySummary>>> {
        let catalog = self.catalog()?;
        self.libraries.get_or_try_init(self.generation(), || {
            let trees = self.with_index(tree_counts)?;
            Ok(crate::catalog::libraries(&catalog, &trees))
        })
    }

    /// The types of the loaded resources with their counts, read once per index update.
    pub fn types(&self) -> Result<Arc<Vec<api::ResourceType>>> {
        self.types.get_or_try_init(self.generation(), || self.with_index(types))
    }

    /// Runs `f` on an index connection with the library map.
    pub fn with_groups<T>(&self, f: impl FnOnce(&Index, &Groups) -> Result<T>) -> Result<T> {
        let groups = self.groups()?;
        self.with_index(|index| f(index, &groups))
    }

    fn refresh_info(&self) -> Result<()> {
        let info = |path: &std::path::Path| -> Result<api::IndexInfo> {
            let totals = match Index::open(path) {
                Ok(index) => index.totals()?,
                // Until the refresh rebuilds it, it holds nothing this version reads.
                Err(e) if e.is::<plumb_db::IndexNeedsRebuild>() => Totals::default(),
                Err(e) => return Err(e),
            };
            Ok(index_info(path, &totals))
        };
        let game = info(&self.setup.paths.game)?;
        let user = match &self.setup.paths.user {
            Some(path) if path.exists() => Some(info(path)?),
            _ => None,
        };
        *self.info.write().unwrap() = (Some(game), user);
        Ok(())
    }

    /// Marks what was read from the indexes before an update as stale, and drops pooled
    /// connections.
    fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.source_cache.clear();
        lock(&self.pool).clear();
        if let Err(e) = self.refresh_info() {
            eprintln!("reading index totals: {e:#}");
        }
    }

    /// The running games with the debugger plugin, as the watcher last saw them.
    pub fn game_processes(&self) -> api::GameProcesses {
        api::GameProcesses {
            processes: lock(&self.game_processes).clone(),
        }
    }

    /// Records the running games, announcing the change if there is one.
    pub fn set_game_processes(&self, processes: Vec<u32>) {
        let mut held = lock(&self.game_processes);
        if *held != processes {
            held.clone_from(&processes);
            let _ = self.events.send(api::Event::GameChanged { processes });
        }
    }

    pub fn status(&self) -> api::Status {
        let (game, user) = self.info.read().unwrap().clone();
        let path = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/");
        api::Status {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            game_dir: path(&self.setup.game_dir),
            user_dir: self.setup.user_dir.as_deref().map(path),
            game_index: game.unwrap_or_else(|| index_info(&self.setup.paths.game, &Totals::default())),
            user_index: user,
            indexing: self.indexing.load(Ordering::Acquire) > 0,
        }
    }

    /// Brings both indexes up to date with the install and the user folder, announcing each
    /// layer's update as events; `None` if a refresh is already running. What was read from an
    /// index that changed is stale from then on. The last event goes out once the status no
    /// longer says indexing, so a client refetching the status on it sees the update finished.
    pub fn refresh(&self) -> Option<api::Refreshed> {
        let _running = match self.refreshing.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let send = |e: api::Event| {
            let _ = self.events.send(e);
        };
        let (layers, last) = {
            let _busy = Busy::start(&self.indexing);
            type Refresh = fn(&Setup) -> Result<Option<api::LayerRefreshed>>;
            let mut layers: Vec<(api::Layer, Refresh)> =
                vec![(api::Layer::Game, |setup| Ok(Some(refresh_game(setup)?.report(setup))))];
            if self.setup.user_dir.is_some() {
                layers.push((api::Layer::User, |setup| {
                    Ok(refresh_user(setup)?.map(|u| u.report(setup)))
                }));
            }
            let mut done = Vec::new();
            let mut last = None;
            for (layer, refresh) in layers {
                if let Some(event) = last.take() {
                    send(event);
                }
                send(api::Event::Indexing { layer });
                let report = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| refresh(&self.setup)))
                    .unwrap_or_else(|panic| Err(anyhow::anyhow!("indexing panicked: {}", panic_message(&*panic))))
                    .unwrap_or_else(|e| Some(failed(layer, self.layer_path(layer), &e)));
                let Some(report) = report else { continue };
                last = Some(match &report.failed {
                    None => {
                        if report.read > 0 || report.removed > 0 {
                            self.invalidate();
                        }
                        api::Event::Indexed {
                            layer,
                            read: report.read,
                            removed: report.removed,
                        }
                    }
                    Some(message) => api::Event::IndexFailed {
                        layer,
                        message: message.clone(),
                    },
                });
                done.push(report);
            }
            // The first catalog request would otherwise wait for it.
            if let Err(e) = self.catalog() {
                eprintln!("reading the catalog: {e:#}");
            }
            // Sources read results from it once it's ready, and the scopes they reach until then.
            let started = std::time::Instant::now();
            match self.compute_results() {
                Ok(_) => eprintln!("tree results: {:.1} s", started.elapsed().as_secs_f32()),
                Err(e) => eprintln!("computing tree results: {e:#}"),
            }
            // The status counts the keys mods differ on from it.
            if self.setup.user_dir.is_some()
                && let Err(e) =
                    self.with_index(|index| crate::mods::Copies::at(index, &self.mod_copies.at(self.generation())))
            {
                eprintln!("scanning user content: {e:#}");
            }
            (done, last)
        };
        if let Some(event) = last {
            send(event);
        }
        Some(api::Refreshed { layers })
    }

    /// The index file of `layer`.
    fn layer_path(&self, layer: api::Layer) -> &std::path::Path {
        match (layer, &self.setup.paths.user) {
            (api::Layer::User, Some(user)) => user,
            _ => &self.setup.paths.game,
        }
    }
}

/// Counts a refresh in progress until dropped, panics included.
struct Busy<'a>(&'a AtomicUsize);

impl<'a> Busy<'a> {
    fn start(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(count)
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_owned())
}

fn index_info(path: &std::path::Path, totals: &Totals) -> api::IndexInfo {
    api::IndexInfo {
        path: path.to_string_lossy().replace('\\', "/"),
        packages: totals.packages.iter().map(|(_, n)| *n as u32).sum(),
        entries: totals.entries as u32,
        contents: totals.contents as u32,
    }
}

/// What updating the game index did.
pub struct GameRefreshed {
    pub updated: Updated,
    pub totals: Totals,
    pub history: Diffed,
    pub derived: Derivation,
}

impl GameRefreshed {
    pub fn report(&self, setup: &Setup) -> api::LayerRefreshed {
        let h = &self.history;
        let notes = vec![
            totals_note(&self.totals),
            format!(
                "pack history: compared {} changed resources, {} changed fields, {:.0} s",
                h.pairs, h.changes, h.seconds
            ),
            derived_note(&self.derived),
        ];
        updated(api::Layer::Game, &setup.paths.game, &self.updated, notes)
    }
}

/// What updating the user-content index did.
pub struct UserRefreshed {
    pub updated: Updated,
    pub overrides: Diffed,
    pub summary: OverrideSummary,
    pub derived: Derivation,
    /// Keys in more than one mod, and of those the ones whose copies differ, counted as the
    /// mods view counts them.
    pub shared: u32,
    pub differing: u32,
}

impl UserRefreshed {
    pub fn report(&self, setup: &Setup) -> api::LayerRefreshed {
        let (s, o) = (&self.summary, &self.overrides);
        let notes = vec![
            derived_note(&self.derived),
            format!(
                "{} copies of game resources, {} of them identical to the game's; compared {} changed ones, {} changed fields, {:.0} s",
                s.overrides, s.identical, o.pairs, o.changes, o.seconds
            ),
            format!(
                "{} keys in more than one package, {} of them with different copies",
                self.shared, self.differing
            ),
        ];
        let path = setup.paths.user.as_deref().unwrap_or(&setup.paths.game);
        updated(api::Layer::User, path, &self.updated, notes)
    }
}

fn updated(layer: api::Layer, path: &std::path::Path, u: &Updated, notes: Vec<String>) -> api::LayerRefreshed {
    api::LayerRefreshed {
        layer,
        path: path.to_string_lossy().into_owned(),
        failed: None,
        read: u.read as u32,
        entries: u.entries as u32,
        unchanged: u.unchanged as u32,
        removed: u.removed as u32,
        errors: u.errors.clone(),
        seconds: u.seconds as f32,
        notes,
    }
}

/// A layer whose update failed with `e`.
fn failed(layer: api::Layer, path: &std::path::Path, e: &anyhow::Error) -> api::LayerRefreshed {
    api::LayerRefreshed {
        failed: Some(format!("{e:#}")),
        notes: Vec::new(),
        ..updated(layer, path, &Updated::default(), Vec::new())
    }
}

/// An index's size, as `plumb index` prints it.
pub fn totals_note(t: &Totals) -> String {
    let roles: Vec<String> = t.packages.iter().map(|(r, n)| format!("{n} {r}")).collect();
    format!(
        "{} entries, {} distinct contents; packages: {}",
        t.entries,
        t.contents,
        roles.join(", ")
    )
}

fn derived_note(d: &Derivation) -> String {
    format!(
        "derived {} new contents: {} references, {} strings, {:.0} s",
        d.contents, d.refs, d.texts, d.seconds
    )
}

/// Updates the game index from the install and compares the fields of its pack history, in
/// one transaction.
pub fn refresh_game(setup: &Setup) -> Result<GameRefreshed> {
    let found = scan_install(&setup.game_dir);
    let mut index = Index::open_writer(&setup.paths.game)?;
    let (updated, history, derived) = index.write(|index| {
        let updated = index.update(&found)?;
        Ok((updated, index.diff_history()?, index.derive(&setup.languages)?))
    })?;
    let totals = index.totals()?;
    Ok(GameRefreshed {
        updated,
        totals,
        history,
        derived,
    })
}

/// Updates the user-content index from the user folder and compares its overrides with the
/// game's copies, in one transaction; `None` without a user folder.
pub fn refresh_user(setup: &Setup) -> Result<Option<UserRefreshed>> {
    let (Some(user_dir), Some(user_db)) = (&setup.user_dir, &setup.paths.user) else {
        return Ok(None);
    };
    let found = scan_user(user_dir);
    let mut index = Index::open_writer(user_db)?;
    index.attach_game(&setup.paths.game)?;
    let (updated, derived, overrides) = index.write(|index| {
        let updated = index.update(&found)?;
        let derived = index.derive(&setup.languages)?;
        Ok((updated, derived, index.diff_overrides()?))
    })?;
    let summary = index.override_summary()?;
    let copies = crate::mods::Copies::read(&index)?;
    Ok(Some(UserRefreshed {
        updated,
        overrides,
        summary,
        derived,
        shared: copies.conflicting().count() as u32,
        differing: copies.differing,
    }))
}

pub(crate) fn layer(l: Layer) -> api::Layer {
    match l {
        Layer::Game => api::Layer::Game,
        Layer::User => api::Layer::User,
    }
}

fn role(r: Role) -> api::Role {
    match r {
        Role::Live => api::Role::Live,
        Role::History => api::Role::History,
        Role::Locale => api::Role::Locale,
        Role::Template => api::Role::Template,
        Role::Save => api::Role::Save,
    }
}

pub fn hex(hash: &[u8; 16]) -> String {
    plumb_core::hash::to_hex(hash)
}

/// The packs of the install and the user folder, in pack order, with their packages per role.
pub fn packs(rows: &[PackageRow]) -> Vec<api::Pack> {
    let mut packs: Vec<api::Pack> = Vec::new();
    for row in rows {
        let l = layer(row.layer);
        let pack = match packs.iter_mut().find(|p| p.code == row.pack && p.layer == l) {
            Some(pack) => pack,
            None => {
                let name = plumb_core::install::UC_PACKS
                    .iter()
                    .find(|p| p.code == row.pack)
                    .map_or(row.pack.as_str(), |p| p.name);
                packs.push(api::Pack {
                    code: row.pack.clone(),
                    name: name.to_owned(),
                    layer: l,
                    live: 0,
                    entries: 0,
                    history: 0,
                    locale: 0,
                    template: 0,
                    save: 0,
                });
                packs.last_mut().unwrap()
            }
        };
        match row.role {
            Role::Live => {
                pack.live += 1;
                pack.entries += row.entries as u32;
            }
            Role::History => pack.history += 1,
            Role::Locale => pack.locale += 1,
            Role::Template => pack.template += 1,
            Role::Save => pack.save += 1,
        }
    }
    packs
}

pub fn package(row: &PackageRow) -> api::Package {
    api::Package {
        path: row.path.clone(),
        layer: layer(row.layer),
        pack: row.pack.clone(),
        rel: row.rel.clone(),
        role: role(row.role),
        position: row.position.map(|p| p as u32),
        size: row.size as u32,
        entries: row.entries as u32,
        error: row.error.clone(),
        provenance: row.provenance.map(crate::game_mods::provenance),
        confidence: row.confidence.map(crate::game_mods::confidence),
        evidence: row.evidence.clone(),
    }
}

/// A page of the entries of the package at `path`; `None` if no index has it.
pub fn entries(index: &Index, path: &str, offset: usize, limit: usize) -> Result<Option<api::Page<api::Entry>>> {
    let Some((total, rows)) = index.entries(path, offset, limit)? else {
        return Ok(None);
    };
    let items = rows
        .iter()
        .map(|e| -> Result<api::Entry> {
            Ok(api::Entry {
                idx: e.idx,
                key: e.key().to_string(),
                type_name: e.type_id.name(),
                type_id: e.type_id.0,
                group: e.group,
                instance: e.instance,
                resource: e.resource,
                stored: e.stored,
                size: e.size,
                hash: e.hash.as_ref().map(hex),
                name: match &e.hash {
                    Some(h) => index.name_of_hash(h)?,
                    None => None,
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(api::Page {
        total: total as u32,
        offset: offset as u32,
        items,
    }))
}

/// The number of trees in each group, the instances with a winning copy.
pub fn tree_counts(index: &Index) -> Result<std::collections::HashMap<i64, u32>> {
    let mut seen = HashSet::new();
    let mut counts = std::collections::HashMap::new();
    for c in index.live_of_type(TypeId::BHAV)? {
        if seen.insert((c.scope, c.instance)) {
            *counts.entry(c.scope).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

/// The types of the loaded resources, by name, with the number of keys of each.
pub fn types(index: &Index) -> Result<Vec<api::ResourceType>> {
    let mut out: Vec<api::ResourceType> = index
        .live_type_counts()?
        .into_iter()
        .map(|(type_id, count)| api::ResourceType {
            type_name: type_id.name(),
            type_id: type_id.0,
            count: count as u32,
        })
        .collect();
    out.sort_by_key(|a| a.type_name.to_lowercase());
    Ok(out)
}

/// The type a `type` parameter names: a known name, a FourCC or a hex value.
pub fn parse_type(name: &str) -> Result<TypeId> {
    match TypeId::from_name(name.trim()) {
        Some(t) => Ok(t),
        None => bail!(BadRequest(format!("{name} is not a type name, FourCC or hex value"))),
    }
}

/// A page of the winning copies of the keys of `type_id`, in key order.
pub fn resources(
    index: &Index,
    type_id: TypeId,
    offset: usize,
    limit: usize,
) -> Result<api::Page<api::ResourceSummary>> {
    let mut live = index.live_of_type(type_id)?;
    live.sort_by_key(|c| (c.scope, c.instance, c.resource));
    let total = live.len();
    let items = live
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|c| -> Result<api::ResourceSummary> {
            Ok(api::ResourceSummary {
                key: index.key_of(type_id, c.scope, c.instance, c.resource)?.to_string(),
                name: index.name_of_hash(&c.hash)?,
                layer: layer(c.layer),
                package: c.path,
                size: c.size,
                hash: hex(&c.hash),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(api::Page {
        total: total as u32,
        offset: offset as u32,
        items,
    })
}

/// The fields that differ from content `old` to `new` of `type_id`, with their values.
pub fn changes(index: &Index, type_id: TypeId, old: &[u8; 16], new: &[u8; 16]) -> Result<api::Changes> {
    Ok(match index.diff_contents(type_id, old, new)? {
        Some(changes) => {
            let value = |v: &Option<_>| v.as_ref().map(ToString::to_string);
            api::Changes::Fields {
                fields: changes
                    .iter()
                    .take(MAX_FIELDS)
                    .map(|c| api::FieldChange {
                        path: c.path.clone(),
                        old: value(&c.old),
                        new: value(&c.new),
                    })
                    .collect(),
                more: changes.len().saturating_sub(MAX_FIELDS) as u32,
            }
        }
        None => api::Changes::None,
    })
}

pub(crate) fn parse_key(key: &str) -> Result<KeyQuery> {
    match key.parse() {
        Ok(key) => Ok(key),
        Err(e) => bail!(BadRequest(format!("{e:#}"))),
    }
}

/// A request the caller got wrong, as opposed to a failure of the daemon.
#[derive(Debug)]
pub struct BadRequest(pub String);

impl std::fmt::Display for BadRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadRequest {}

/// A request for something that isn't there: a resource that isn't loaded, an unknown package.
#[derive(Debug)]
pub struct NotFound(pub String);

impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotFound {}

/// The live copies of `key`, the winning one first, with the fields each changes in the copy
/// beneath it if `fields`.
pub fn overrides(index: &Index, key: &str, fields: bool) -> Result<api::OverrideStack> {
    let query = parse_key(key)?;
    let copies = index.copies(&query)?;
    let live: Vec<&Copy> = copies.iter().filter(|c| c.role == Role::Live).collect();
    let mut out = Vec::new();
    for (i, c) in live.iter().enumerate() {
        let beneath = live[i + 1..].iter().find(|b| b.resource == c.resource);
        let changes = match (fields, beneath.and_then(|b| b.hash), c.hash) {
            (true, Some(old), Some(new)) if old != new => Some(changes(index, query.type_id, &old, &new)?),
            _ => None,
        };
        out.push(api::LiveCopy {
            layer: layer(c.layer),
            package: c.path.clone(),
            pack: c.pack.clone(),
            rel: c.rel.clone(),
            resource: c.resource,
            hash: c.hash.as_ref().map(hex),
            same_as_beneath: beneath.is_some_and(|b| b.hash == c.hash),
            changes,
        });
    }
    Ok(api::OverrideStack {
        key: query.to_string(),
        copies: out,
        others: copies.iter().filter(|c| c.role != Role::Live).count() as u32,
    })
}

/// The versions of `key` across the packs' copies of each newest-pack-only file holding it, with
/// what changed from version to version if `fields`.
pub fn pack_history(index: &Index, key: &str, fields: bool) -> Result<api::History> {
    let query = parse_key(key)?;
    let copies = index.copies(&query)?;
    let mut files: Vec<(&str, u32)> = copies
        .iter()
        .filter(|c| c.role == Role::History)
        .map(|c| (c.rel.as_str(), c.resource))
        .collect();
    files.sort();
    files.dedup();
    let game: Vec<Copy> = copies.iter().filter(|c| c.layer == Layer::Game).cloned().collect();
    let mut out = Vec::new();
    for (rel, resource) in files {
        let mut versions = Vec::new();
        let mut previous: Option<[u8; 16]> = None;
        for v in history(&game, rel, resource, &index.packs_with(rel)?) {
            let changes = match (fields, previous, v.hash) {
                (true, Some(old), Some(new)) => Some(changes(index, query.type_id, &old, &new)?),
                _ => None,
            };
            previous = v.hash;
            versions.push(api::Version {
                packs: v.packs,
                hash: v.hash.as_ref().map(hex),
                changes,
            });
        }
        out.push(api::HistoryFile {
            rel: rel.to_owned(),
            resource,
            versions,
        });
    }
    Ok(api::History {
        key: query.to_string(),
        files: out,
    })
}

/// A reference's scope as the index stores it.
fn ref_scope(scope: u8) -> Option<api::Scope> {
    use api::Scope::*;
    [Private, Semiglobal, Global, Own, Guid, Name]
        .get(scope as usize)
        .copied()
}

/// The key a key URI names, or for `plumb:lua/<script name>` the script of that name.
fn key_or_script(index: &Index, key: &str) -> Result<KeyQuery> {
    match crate::entity::Address::parse(key)? {
        crate::entity::Address::Lua(address) => crate::entity::script_key(index, address),
        _ => parse_key(key),
    }
}

/// What the winning copy of `key` refers to, and at most `limit` of the winning copies that
/// refer to it. `key` may be `plumb:lua/<script name>`.
pub fn references(index: &Index, groups: &Groups, key: &str, limit: usize) -> Result<api::References> {
    let query = key_or_script(index, key)?;
    let note = match index.winner_of(&query)? {
        Some(w) => crate::lua::no_effect(query.type_id, layer(w.layer)).map(str::to_owned),
        None => None,
    };
    let named = |k: &KeyQuery| -> Result<api::Named> {
        Ok(api::Named {
            key: k.to_string(),
            name: index.name_of(k)?,
        })
    };
    let mut outgoing = Vec::new();
    for r in index.references_from_in(&query, groups)? {
        let Some(scope) = ref_scope(r.scope) else { continue };
        outgoing.push(api::OutgoingRef {
            site: r.site,
            via: r.via,
            type_name: r.type_id.name(),
            scope,
            instance: r.instance,
            sub: r.sub,
            targets: r.targets.iter().map(named).collect::<Result<_>>()?,
            depends_on_object: r.depends_on_object,
            symbol: r.symbol,
        });
    }
    let incoming = index.references_to_in(&query, groups)?;
    let more_incoming = incoming.len().saturating_sub(limit) as u32;
    Ok(api::References {
        key: query.to_string(),
        name: index.name_of(&query)?,
        note,
        outgoing,
        incoming: incoming
            .into_iter()
            .take(limit)
            .map(|r| api::IncomingRef {
                key: r.key.to_string(),
                name: r.name,
                layer: layer(r.layer),
                package: r.package,
                pack: r.pack,
                rel: r.rel,
                site: r.site,
                via: r.via,
                sub: r.sub,
                symbol: r.symbol,
            })
            .collect(),
        more_incoming,
    })
}

/// Loaded resources matching `text`: a key URI or a GUID exactly, then names containing it and
/// strings with its words, at most `limit` of each.
pub fn search(index: &Index, groups: &Groups, text: &str, limit: usize, lang: u8) -> Result<Vec<api::SearchHit>> {
    let mut out = exact_hits(index, text, None)?;
    let hits = index.search(text, limit, lang)?;
    // Objects whose catalog name matched, before the strings.
    out.extend(catalog_hits(index, groups, &hits)?);
    out.extend(hits.into_iter().filter_map(db_hit));
    out.extend(lua_hits(text, limit));
    Ok(out)
}

/// A page of the hits of one kind of [`search`]: at most `limit` from `offset` on.
pub fn search_kind(
    index: &Index,
    groups: &Groups,
    text: &str,
    kind: api::SearchKind,
    offset: usize,
    limit: usize,
    lang: u8,
) -> Result<api::SearchPage> {
    use api::SearchKind as K;
    // One more than the page, to tell whether more follow.
    let wanted = offset + limit + 1;
    let mut hits = match kind {
        K::Key | K::Guid => exact_hits(index, text, Some(kind))?,
        K::Tree | K::Object | K::Constants | K::Semiglobal | K::String => {
            let (hits, has_more) = index.search_page(text, kind.as_str(), offset, limit, lang)?;
            return Ok(api::SearchPage {
                hits: hits.into_iter().filter_map(db_hit).collect(),
                offset: offset as u32,
                has_more,
            });
        }
        // Catalog names are the first string of a catalog table; most matching strings aren't.
        K::Catalog => catalog_hits(
            index,
            groups,
            &index.search_kind(text, Some("string"), wanted * 8, lang)?,
        )?,
        K::Lua => lua_hits(text, wanted),
    };
    let has_more = hits.len() > offset + limit;
    hits.truncate(offset + limit);
    Ok(api::SearchPage {
        hits: hits.into_iter().skip(offset).collect(),
        offset: offset as u32,
        has_more,
    })
}

/// The loaded key `text` is, or the objects with the GUID it is; only those of `kind` with one.
fn exact_hits(index: &Index, text: &str, kind: Option<api::SearchKind>) -> Result<Vec<api::SearchHit>> {
    let mut out = Vec::new();
    let mut exact = |key: &KeyQuery, kind: api::SearchKind| -> Result<()> {
        if let Some(w) = index.winner_of(key)? {
            out.push(api::SearchHit {
                key: key.to_string(),
                kind,
                text: index.name_of(key)?.unwrap_or_default(),
                index: None,
                language: None,
                layer: layer(w.layer),
                pack: w.pack,
                rel: w.rel,
            });
        }
        Ok(())
    };
    let wants = |k: api::SearchKind| kind.is_none_or(|kind| kind == k);
    if wants(api::SearchKind::Key)
        && let Ok(key) = text.trim().parse::<KeyQuery>()
    {
        exact(&key, api::SearchKind::Key)?;
    }
    let hex = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    if wants(api::SearchKind::Guid)
        && hex.len() == 8
        && let Ok(guid) = u32::from_str_radix(hex, 16)
    {
        for key in index.objects_with_guid(guid)? {
            exact(&key, api::SearchKind::Guid)?;
        }
    }
    Ok(out)
}

/// The objects whose catalog name is one of the strings in `hits`.
fn catalog_hits(index: &Index, groups: &Groups, hits: &[plumb_db::Hit]) -> Result<Vec<api::SearchHit>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let catalog_names = hits
        .iter()
        .filter(|h| h.kind == "string" && h.key.type_id == TypeId::CTSS && h.index == Some(0));
    for hit in catalog_names {
        for r in index.references_to_in(&hit.key, groups)? {
            if r.via == "catalog"
                && r.key.type_id == TypeId::OBJD
                && !is_tile(index, &r.key)?
                && seen.insert(r.key.to_string())
            {
                out.push(api::SearchHit {
                    key: r.key.to_string(),
                    kind: api::SearchKind::Catalog,
                    text: hit.text.clone(),
                    index: None,
                    language: hit.language.map(crate::language::code),
                    layer: layer(r.layer),
                    pack: r.pack,
                    rel: r.rel,
                });
            }
        }
    }
    Ok(out)
}

fn db_hit(hit: plumb_db::Hit) -> Option<api::SearchHit> {
    let kind: api::SearchKind = hit.kind.parse().ok()?;
    // A script is named by the game's Lua state; a mod's copy of one never loads.
    let key = match kind {
        api::SearchKind::Lua if hit.layer == Layer::User => return None,
        api::SearchKind::Lua => format!("plumb:lua/{}", hit.text),
        _ => hit.key.to_string(),
    };
    Some(api::SearchHit {
        key,
        kind,
        text: hit.text,
        index: hit.index,
        language: hit.language.map(crate::language::code),
        layer: layer(hit.layer),
        pack: hit.pack,
        rel: hit.rel,
    })
}

fn lua_hits(text: &str, limit: usize) -> Vec<api::SearchHit> {
    crate::lua::find(text, limit)
        .into_iter()
        .map(|(id, signature)| api::SearchHit {
            key: id,
            kind: api::SearchKind::Lua,
            text: signature,
            index: None,
            language: None,
            layer: api::Layer::Game,
            pack: String::new(),
            rel: String::new(),
        })
        .collect()
}

/// Whether the OBJD at `key` is a tile of a multi-tile object other than its lead.
fn is_tile(index: &Index, key: &KeyQuery) -> Result<bool> {
    let Some(winner) = index.winner_of(key)? else {
        return Ok(false);
    };
    let Ok(objd) = plumb_resources::Objd::parse(&index.contents(&winner)?) else {
        return Ok(false);
    };
    Ok(plumb_resources::objd::is_secondary_tile(&objd.fields))
}

/// The contents of the copy of `query` whose content hash is `hash` (32 hex digits), from the
/// override stack or pack history: its package path, its hash and its contents.
pub fn copy_contents(index: &Index, query: &KeyQuery, hash: &str) -> Result<(String, [u8; 16], Vec<u8>)> {
    let want = plumb_core::hash::parse_hex::<16>(hash);
    let found = index
        .copies(query)?
        .into_iter()
        .find(|c| want.is_some() && c.hash == want);
    let Some(found) = found else {
        bail!(BadRequest(format!("{query} has no copy {hash}")));
    };
    let package = index.package(&found.path)?;
    let Some(entry) = package.entries.get(found.idx as usize) else {
        bail!("{} has no entry {}", found.path, found.idx);
    };
    Ok((
        found.path.clone(),
        found.hash.unwrap_or_default(),
        package.read(entry)?.into_owned(),
    ))
}

/// The decompressed contents of the winning copy of `key`, or of the copy whose content hash is
/// `copy`.
pub fn bytes(index: &Index, key: &str, copy: Option<&str>) -> Result<Vec<u8>> {
    let query = parse_key(key)?;
    if let Some(hash) = copy {
        return Ok(copy_contents(index, &query, hash)?.2);
    }
    let Some(winner) = index.winner_of(&query)? else {
        bail!(NotFound(format!("{query} is not loaded")));
    };
    index.contents(&winner)
}

/// A group view with one resource's contents replaced, to read a copy other than the winner.
struct WithCopy<'a> {
    base: &'a plumb_db::GroupView,
    key: plumb_core::ResourceKey,
    data: Vec<u8>,
}

impl plumb_source::Resources for WithCopy<'_> {
    fn keys(&self) -> Vec<plumb_core::ResourceKey> {
        self.base.keys()
    }

    fn get(&self, key: &plumb_core::ResourceKey) -> Option<std::borrow::Cow<'_, [u8]>> {
        if *key == self.key {
            Some(std::borrow::Cow::Borrowed(&self.data))
        } else {
            self.base.get(key)
        }
    }
}

/// The text form of the winning copy of `key`, written with names from its group, its
/// semi-global library and the global group.
pub fn read(index: &Index, key: &str) -> Result<api::ResourceText> {
    read_copy(index, &index.groups()?, key, None)
}

/// [`read`], or of the copy whose content hash is `copy`.
pub fn read_copy(index: &Index, groups: &Groups, key: &str, copy: Option<&str>) -> Result<api::ResourceText> {
    read_copy_view(index, groups, key, copy, crate::lua::LuaView::Source)
}

/// [`read_copy`] with a Lua script read the way `lua` says.
pub fn read_copy_view(
    index: &Index,
    groups: &Groups,
    key: &str,
    copy: Option<&str>,
    lua: crate::lua::LuaView,
) -> Result<api::ResourceText> {
    let query = key_or_script(index, key)?;
    let Some(winner) = index.winner_of(&query)? else {
        bail!(NotFound(format!("{query} is not loaded")));
    };
    // The view below skips what it can't read; its own package says why.
    index.package(&winner.path)?;
    let scope = query.scope();
    let mut scopes = vec![scope];
    scopes.extend(groups.semiglobal_of(scope));
    // A semi-global group is named by its users' GLOBs, which place it under `semiglobals/`.
    scopes.extend(groups.users(scope).first());
    scopes.push(i64::from(plumb_db::GLOBAL_GROUP));
    scopes.sort_unstable();
    scopes.dedup();
    let view = index.group_view(&scopes)?;
    let group = u32::try_from(scope).unwrap_or(u32::MAX);
    let resource_key = plumb_core::ResourceKey {
        type_id: query.type_id,
        group,
        instance: query.instance,
        resource: query.resource.unwrap_or(0),
    };
    let symbols = plumb_source::PackageSymbols::new(&view);
    let layout = plumb_source::Layout::new(&view, &symbols, Some(&[group]));
    let copied = copy.map(|h| copy_contents(index, &query, h)).transpose()?;
    let with_copy = copied.as_ref().map(|(_, _, data)| WithCopy {
        base: &view,
        key: resource_key,
        data: data.clone(),
    });
    let resources: &dyn plumb_source::Resources = match &with_copy {
        Some(w) => w,
        None => &view,
    };
    let Some(file) = layout.resource_file(resources, &symbols, resource_key) else {
        bail!("{query} can't be read");
    };
    let (form, note) = match &file.form {
        plumb_source::Form::Sasm => (api::ResourceForm::Sasm, None),
        plumb_source::Form::Toml => (api::ResourceForm::Toml, None),
        plumb_source::Form::Text => (api::ResourceForm::Text, None),
        plumb_source::Form::Group => (api::ResourceForm::Group, None),
        plumb_source::Form::Raw(why) => (api::ResourceForm::Raw, why.clone()),
    };
    let mut text = (form != api::ResourceForm::Raw).then(|| String::from_utf8_lossy(&file.data).into_owned());
    let mut note = note;
    if form == api::ResourceForm::Raw
        && let Some(script) = crate::lua::view(query.type_id, &file.data, lua)
    {
        match script {
            Ok(script) => {
                text = Some(script.text);
                note = Some(script.note);
            }
            Err(e) => note = Some(format!("The Lua chunk can't be read: {e}")),
        }
    }
    if let Some(why) = crate::lua::no_effect(query.type_id, layer(winner.layer)) {
        note = Some(note.map_or_else(|| why.to_owned(), |n| format!("{n}. {why}")));
    }
    Ok(api::ResourceText {
        key: query.to_string(),
        path: file.path,
        form,
        text,
        note,
        size: file.data.len() as u32,
        layer: layer(winner.layer),
        package: copied.map_or(winner.path, |(path, _, _)| path),
    })
}
