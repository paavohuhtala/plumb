//! The query layer every client shares: the daemon's routes, its MCP tools and the CLI without
//! a daemon all answer through these functions.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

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
    pub(crate) mod_copies: Cached<crate::mods::Copies>,
    pub(crate) thumbnail_seeds: Cached<crate::thumbnail::Seeds>,
    /// The temps each shared tree returns results in, over the whole load order.
    results: Cached<sima_decompile::Results>,
    info: RwLock<(Option<api::IndexInfo>, Option<api::IndexInfo>)>,
    indexing: AtomicUsize,
    pub events: broadcast::Sender<api::Event>,
    pub annotations: crate::annotations::Store,
    pub library: crate::library::Store,
    source_cache: crate::source::SourceCache,
}

impl Workspace {
    /// Opens both indexes once, which creates them or rebuilds one of an older schema before
    /// anything else reads them.
    pub fn new(setup: Setup) -> Result<Self> {
        Index::open(&setup.paths.game)?;
        if let Some(user) = &setup.paths.user {
            Index::open(user)?;
        }
        let annotations = crate::annotations::Store::new(setup.annotations.clone());
        let library = crate::library::Store::new(setup.library.clone());
        let ws = Self {
            setup,
            pool: Mutex::new(Vec::new()),
            generation: AtomicU64::new(0),
            packages: Cached::default(),
            catalog: Cached::default(),
            groups: Cached::default(),
            mmats: Cached::default(),
            mod_copies: Cached::default(),
            thumbnail_seeds: Cached::default(),
            results: Cached::default(),
            info: RwLock::new((None, None)),
            indexing: AtomicUsize::new(0),
            events: broadcast::channel(64).0,
            annotations,
            library,
            source_cache: crate::source::SourceCache::default(),
        };
        ws.refresh_info()?;
        Ok(ws)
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
    fn compute_results(&self) -> Result<Arc<sima_decompile::Results>> {
        let groups = self.groups()?;
        self.results.get_or_try_init(self.generation(), || {
            self.with_index(|index| {
                let view = index.type_view(TypeId::BHAV)?;
                let semiglobal_of = |g: u32| groups.semiglobal_of(i64::from(g)).and_then(|s| u32::try_from(s).ok());
                Ok(sima_decompile::Results::new(&view, None, &semiglobal_of))
            })
        })
    }

    /// The index generation: it goes up with every index update.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Runs `f` on an index connection from the pool. A connection opened before an index
    /// update (which may predate the user-content index) isn't returned to it.
    pub fn with_index<T>(&self, f: impl FnOnce(&Index) -> Result<T>) -> Result<T> {
        let generation = self.generation();
        let pooled = lock(&self.pool).pop().filter(|(g, _)| *g == generation);
        let index = match pooled {
            Some((_, index)) => index,
            None => self.setup.paths.open()?,
        };
        let out = f(&index);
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

    /// Runs `f` on an index connection with the library map.
    pub fn with_groups<T>(&self, f: impl FnOnce(&Index, &Groups) -> Result<T>) -> Result<T> {
        let groups = self.groups()?;
        self.with_index(|index| f(index, &groups))
    }

    fn refresh_info(&self) -> Result<()> {
        let info = |path: &std::path::Path| -> Result<api::IndexInfo> {
            let totals = Index::open(path)?.totals()?;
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
            differing_keys: self.mod_copies.peek(self.generation()).map(|c| c.differing),
        }
    }

    /// Brings both indexes up to date with the install and the user folder, announcing each
    /// layer's update as events. The last event goes out once the status no longer says
    /// indexing, so a client refetching the status on it sees the update finished.
    pub fn refresh(&self) {
        let send = |e: api::Event| {
            let _ = self.events.send(e);
        };
        let last = {
            let _busy = Busy::start(&self.indexing);
            type Refresh = fn(&Setup) -> Result<Updated>;
            let mut layers: Vec<(api::Layer, Refresh)> =
                vec![(api::Layer::Game, |setup| Ok(refresh_game(setup)?.updated))];
            if self.setup.user_dir.is_some() {
                layers.push((api::Layer::User, |setup| {
                    Ok(refresh_user(setup)?.map(|u| u.updated).unwrap_or_default())
                }));
            }
            let mut last = None;
            for (layer, refresh) in layers {
                if let Some(event) = last.take() {
                    send(event);
                }
                send(api::Event::Indexing { layer });
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| refresh(&self.setup)))
                    .unwrap_or_else(|panic| Err(anyhow::anyhow!("indexing panicked: {}", panic_message(&*panic))));
                last = Some(match done {
                    Ok(updated) => {
                        self.invalidate();
                        api::Event::Indexed {
                            layer,
                            read: updated.read as u32,
                            removed: updated.removed as u32,
                        }
                    }
                    Err(e) => api::Event::IndexFailed {
                        layer,
                        message: format!("{e:#}"),
                    },
                });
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
            last
        };
        if let Some(event) = last {
            send(event);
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

/// What updating the user-content index did.
pub struct UserRefreshed {
    pub updated: Updated,
    pub overrides: Diffed,
    pub summary: OverrideSummary,
    pub derived: Derivation,
}

/// Updates the game index from the install and compares the fields of its pack history.
pub fn refresh_game(setup: &Setup) -> Result<GameRefreshed> {
    let found = scan_install(&setup.game_dir);
    let mut index = Index::open(&setup.paths.game)?;
    let updated = index.update(&found)?;
    let totals = index.totals()?;
    let history = index.diff_history()?;
    let derived = index.derive(&setup.languages)?;
    Ok(GameRefreshed {
        updated,
        totals,
        history,
        derived,
    })
}

/// Updates the user-content index from the user folder and compares its overrides with the
/// game's copies; `None` without a user folder.
pub fn refresh_user(setup: &Setup) -> Result<Option<UserRefreshed>> {
    let (Some(user_dir), Some(user_db)) = (&setup.user_dir, &setup.paths.user) else {
        return Ok(None);
    };
    let found = scan_user(user_dir);
    let mut index = Index::open(user_db)?;
    let updated = index.update(&found)?;
    let derived = index.derive(&setup.languages)?;
    index.attach_game(&setup.paths.game)?;
    let overrides = index.diff_overrides()?;
    let summary = index.override_summary()?;
    Ok(Some(UserRefreshed {
        updated,
        overrides,
        summary,
        derived,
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
                packs.push(api::Pack {
                    code: row.pack.clone(),
                    layer: l,
                    live: 0,
                    history: 0,
                    locale: 0,
                    template: 0,
                });
                packs.last_mut().unwrap()
            }
        };
        match row.role {
            Role::Live => pack.live += 1,
            Role::History => pack.history += 1,
            Role::Locale => pack.locale += 1,
            Role::Template => pack.template += 1,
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
    [Private, Semiglobal, Global, Own, Guid].get(scope as usize).copied()
}

/// What the winning copy of `key` refers to, and at most `limit` of the winning copies that
/// refer to it.
pub fn references(index: &Index, groups: &Groups, key: &str, limit: usize) -> Result<api::References> {
    let query = parse_key(key)?;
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
        });
    }
    let incoming = index.references_to_in(&query, groups)?;
    let more_incoming = incoming.len().saturating_sub(limit) as u32;
    Ok(api::References {
        key: query.to_string(),
        name: index.name_of(&query)?,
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
            })
            .collect(),
        more_incoming,
    })
}

/// Loaded resources matching `text`: a key URI or a GUID exactly, then names containing it and
/// strings with its words, at most `limit` of each.
pub fn search(index: &Index, groups: &Groups, text: &str, limit: usize, lang: u8) -> Result<Vec<api::SearchHit>> {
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
    if let Ok(key) = text.trim().parse::<KeyQuery>() {
        exact(&key, api::SearchKind::Key)?;
    }
    let hex = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    if hex.len() == 8
        && let Ok(guid) = u32::from_str_radix(hex, 16)
    {
        for key in index.objects_with_guid(guid)? {
            exact(&key, api::SearchKind::Guid)?;
        }
    }
    let hits = index.search(text, limit, lang)?;
    // Objects whose catalog name matched, before the strings.
    let catalog_names: Vec<_> = hits
        .iter()
        .filter(|h| h.kind == "string" && h.key.type_id == TypeId::CTSS && h.index == Some(0))
        .collect();
    if !catalog_names.is_empty() {
        let mut seen = HashSet::new();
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
    }
    for hit in hits {
        let Ok(kind) = hit.kind.parse() else { continue };
        out.push(api::SearchHit {
            key: hit.key.to_string(),
            kind,
            text: hit.text,
            index: hit.index,
            language: hit.language.map(crate::language::code),
            layer: layer(hit.layer),
            pack: hit.pack,
            rel: hit.rel,
        });
    }
    out.extend(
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
            }),
    );
    Ok(out)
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
    let query = parse_key(key)?;
    let Some(winner) = index.winner_of(&query)? else {
        bail!(NotFound(format!("{query} is not loaded")));
    };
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
        plumb_source::Form::Group => (api::ResourceForm::Group, None),
        plumb_source::Form::Raw(why) => (api::ResourceForm::Raw, why.clone()),
    };
    let text = (form != api::ResourceForm::Raw).then(|| String::from_utf8_lossy(&file.data).into_owned());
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
