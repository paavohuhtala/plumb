//! The query layer every client shares: the daemon's routes, its MCP tools and the CLI without
//! a daemon all answer through these functions.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::TypeId;
use plumb_db::{
    Copy, Diffed, Index, IndexPaths, KeyQuery, Layer, OverrideSummary, PackageRow, Role, Totals, Updated, history,
    scan_install, scan_user,
};
use tokio::sync::broadcast;

/// The install a daemon serves.
#[derive(Debug, Clone)]
pub struct Setup {
    pub game_dir: PathBuf,
    pub user_dir: Option<PathBuf>,
    pub paths: IndexPaths,
}

/// Field changes listed per copy or version.
pub const MAX_FIELDS: usize = 40;

/// What the daemon holds: the install, a pool of index connections, the indexes' package lists
/// and the event channel.
pub struct Workspace {
    pub setup: Setup,
    pool: Mutex<Vec<Index>>,
    packages: RwLock<Option<Arc<Vec<PackageRow>>>>,
    info: RwLock<(Option<api::IndexInfo>, Option<api::IndexInfo>)>,
    indexing: Mutex<usize>,
    pub events: broadcast::Sender<api::Event>,
}

impl Workspace {
    /// Opens both indexes once, which creates them or rebuilds one of an older schema before
    /// anything else reads them.
    pub fn new(setup: Setup) -> Result<Self> {
        Index::open(&setup.paths.game)?;
        if let Some(user) = &setup.paths.user {
            Index::open(user)?;
        }
        let ws = Self {
            setup,
            pool: Mutex::new(Vec::new()),
            packages: RwLock::new(None),
            info: RwLock::new((None, None)),
            indexing: Mutex::new(0),
            events: broadcast::channel(64).0,
        };
        ws.refresh_info()?;
        Ok(ws)
    }

    /// Runs `f` on an index connection from the pool.
    pub fn with_index<T>(&self, f: impl FnOnce(&Index) -> Result<T>) -> Result<T> {
        let index = self.pool.lock().unwrap().pop();
        let index = match index {
            Some(index) => index,
            None => self.setup.paths.open()?,
        };
        let out = f(&index);
        self.pool.lock().unwrap().push(index);
        out
    }

    /// The packages of both indexes, read once per index update.
    pub fn package_rows(&self) -> Result<Arc<Vec<PackageRow>>> {
        if let Some(rows) = self.packages.read().unwrap().as_ref() {
            return Ok(rows.clone());
        }
        let rows = Arc::new(self.with_index(|index| index.packages())?);
        *self.packages.write().unwrap() = Some(rows.clone());
        Ok(rows)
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

    /// Drops what was read from the indexes before an update: pooled connections (which may
    /// predate the user-content index) and the package lists.
    fn invalidate(&self) {
        self.pool.lock().unwrap().clear();
        *self.packages.write().unwrap() = None;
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
            indexing: *self.indexing.lock().unwrap() > 0,
        }
    }

    /// Brings both indexes up to date with the install and the user folder, announcing each
    /// layer's update as events.
    pub fn refresh(&self) {
        *self.indexing.lock().unwrap() += 1;
        let send = |e: api::Event| {
            let _ = self.events.send(e);
        };
        send(api::Event::Indexing {
            layer: api::Layer::Game,
        });
        match refresh_game(&self.setup) {
            Ok(game) => {
                self.invalidate();
                send(api::Event::Indexed {
                    layer: api::Layer::Game,
                    read: game.updated.read as u32,
                    removed: game.updated.removed as u32,
                });
            }
            Err(e) => send(api::Event::IndexFailed {
                layer: api::Layer::Game,
                message: format!("{e:#}"),
            }),
        }
        if self.setup.user_dir.is_some() {
            send(api::Event::Indexing {
                layer: api::Layer::User,
            });
            match refresh_user(&self.setup) {
                Ok(user) => {
                    self.invalidate();
                    let updated = user.map(|u| u.updated).unwrap_or_default();
                    send(api::Event::Indexed {
                        layer: api::Layer::User,
                        read: updated.read as u32,
                        removed: updated.removed as u32,
                    });
                }
                Err(e) => send(api::Event::IndexFailed {
                    layer: api::Layer::User,
                    message: format!("{e:#}"),
                }),
            }
        }
        *self.indexing.lock().unwrap() -= 1;
    }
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
}

/// What updating the user-content index did.
pub struct UserRefreshed {
    pub updated: Updated,
    pub overrides: Diffed,
    pub summary: OverrideSummary,
}

/// Updates the game index from the install and compares the fields of its pack history.
pub fn refresh_game(setup: &Setup) -> Result<GameRefreshed> {
    let found = scan_install(&setup.game_dir);
    let mut index = Index::open(&setup.paths.game)?;
    let updated = index.update(&found)?;
    let totals = index.totals()?;
    let history = index.diff_history()?;
    Ok(GameRefreshed {
        updated,
        totals,
        history,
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
    index.attach_game(&setup.paths.game)?;
    let overrides = index.diff_overrides()?;
    let summary = index.override_summary()?;
    Ok(Some(UserRefreshed {
        updated,
        overrides,
        summary,
    }))
}

fn layer(l: Layer) -> api::Layer {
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
    hash.iter().map(|b| format!("{b:02x}")).collect()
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
    }
}

/// A page of the entries of the package at `path`; `None` if no index has it.
pub fn entries(index: &Index, path: &str, offset: usize, limit: usize) -> Result<Option<api::Page<api::Entry>>> {
    let Some((total, rows)) = index.entries(path, offset, limit)? else {
        return Ok(None);
    };
    let items = rows
        .iter()
        .map(|e| api::Entry {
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
        })
        .collect();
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

fn parse_key(key: &str) -> Result<KeyQuery> {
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
