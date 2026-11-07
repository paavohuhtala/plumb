//! Installed mods as packages: what each adds and overrides, and where they collide.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_db::{Index, Layer, UserEntry};

use crate::cache::At;
use crate::workspace::NotFound;

pub(crate) type Key = (u32, i64, u32, u32);

/// The key copies collide on: the entry's key, except that a `*.bundle.package`'s local
/// (`0xFFFFFFFF`) resources are its own, keyed by a scope below zero from its load position, so
/// they meet no real or local group.
///
/// Inferred, mechanism not traced: EA's bonus bundles carry the same OBJD, GLOB, STR# and TTAB
/// keys in `0xFFFFFFFF` and all work side by side in game, so the game resolves a bundle's local
/// keys per package (docs/research/r3-resource-loading.md, "Local group `0xFFFFFFFF` and
/// Groups.cache"). Bundles' resources in real groups follow the normal rules.
pub(crate) fn key(e: &UserEntry) -> Key {
    let scope = if e.scope == i64::from(u32::MAX) && is_bundle(&e.package) {
        -1 - e.position
    } else {
        e.scope
    };
    (e.type_id.0, scope, e.instance, e.resource)
}

fn is_bundle(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".bundle.package")
}

/// Whether `copies` copies of `e`'s key in different mods make a conflict: whenever there are two
/// or more. Research is checking the CAS types the game may merge or read per package (NmaP,
/// `CDB467B8`, `ADEE8D84`, maybe 3IDR and GZPS); exceptions go here.
pub(crate) fn counts_as_conflict(_e: &UserEntry, copies: usize) -> bool {
    copies > 1
}

fn hex(h: &Option<[u8; 16]>) -> Option<String> {
    h.map(|h| plumb_core::hash::to_hex(&h))
}

/// The user entries, each package's first copy of a key only, and the copies of each key,
/// the one in use first.
pub struct Copies {
    pub(crate) entries: Vec<UserEntry>,
    pub(crate) by_key: HashMap<Key, Vec<usize>>,
    /// Each user package's file size in bytes.
    pub(crate) sizes: HashMap<String, u64>,
    /// The keys two or more packages carry in copies that differ.
    pub differing: u32,
}

impl Copies {
    /// The scan in `scan`, made once per index generation.
    pub fn at(index: &Index, scan: &At<Self>) -> Result<Arc<Self>> {
        scan.get(|| Self::read(index))
    }

    fn read(index: &Index) -> Result<Self> {
        let sizes = index
            .packages()?
            .into_iter()
            .filter(|p| p.layer == Layer::User)
            .map(|p| (p.path, p.size))
            .collect();
        Ok(Self::new(index.user_entries()?, sizes))
    }

    /// The copies among `entries`, which are in load order from the first package.
    pub(crate) fn new(entries: Vec<UserEntry>, sizes: HashMap<String, u64>) -> Self {
        let mut seen = std::collections::HashSet::new();
        let entries: Vec<UserEntry> = entries
            .into_iter()
            .filter(|e| seen.insert((e.package.clone(), key(e))))
            .collect();
        let mut by_key: HashMap<Key, Vec<usize>> = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            by_key.entry(key(e)).or_default().push(i);
        }
        for copies in by_key.values_mut() {
            copies.sort_by_key(|&i| std::cmp::Reverse(entries[i].position));
        }
        let mut c = Self {
            entries,
            by_key,
            sizes,
            differing: 0,
        };
        c.differing = c.conflicting().filter(|(_, _, identical)| !identical).count() as u32;
        c
    }

    pub(crate) fn copies(&self, e: &UserEntry) -> &[usize] {
        &self.by_key[&key(e)]
    }

    /// Whether `e`'s key is a conflict between mods.
    fn shared(&self, e: &UserEntry) -> bool {
        counts_as_conflict(e, self.copies(e).len())
    }

    /// The keys that are conflicts, with their copies and whether those are all identical.
    pub(crate) fn conflicting(&self) -> impl Iterator<Item = (&Key, &[usize], bool)> {
        self.by_key
            .iter()
            .filter(|(_, copies)| counts_as_conflict(&self.entries[copies[0]], copies.len()))
            .map(|(k, copies)| {
                let first = &self.entries[copies[0]].hash;
                let identical = copies.iter().all(|&i| self.entries[i].hash == *first);
                (k, copies.as_slice(), identical)
            })
    }

    /// The conflict on the key with `copies`, for the API.
    pub(crate) fn item(&self, index: &Index, copies: &[usize], identical: bool) -> Result<api::Conflict> {
        let e = &self.entries[copies[0]];
        let query = index.key_of(e.type_id, e.scope, e.instance, e.resource)?;
        Ok(api::Conflict {
            key: query.to_string(),
            name: index.name_of(&query)?,
            type_name: e.type_id.name(),
            copies: copies
                .iter()
                .map(|&i| api::ConflictCopy {
                    package: self.entries[i].package.clone(),
                    hash: hex(&self.entries[i].hash),
                    position: self.entries[i].position,
                })
                .collect(),
            identical,
            overrides_game: e.game.is_some(),
            category: crate::conflicts::category(e.type_id),
        })
    }
}

/// One row per user package, in load order.
pub fn mods(index: &Index, scan: &At<Copies>) -> Result<api::Mods> {
    let c = Copies::at(index, scan)?;
    let mut order: Vec<String> = Vec::new();
    let mut rows: HashMap<String, api::ModPackage> = HashMap::new();
    let mut types: HashMap<String, BTreeMap<String, u32>> = HashMap::new();
    let mut with: HashMap<String, BTreeMap<String, (u32, u32)>> = HashMap::new();
    for (i, e) in c.entries.iter().enumerate() {
        let row = rows.entry(e.package.clone()).or_insert_with(|| {
            order.push(e.package.clone());
            api::ModPackage {
                path: e.package.clone(),
                rel: e.rel.clone(),
                position: e.position,
                entries: 0,
                adds: 0,
                overrides_game: 0,
                conflicts: 0,
                wins: 0,
                identical: 0,
                types: Vec::new(),
                with: Vec::new(),
            }
        });
        row.entries += 1;
        *types
            .entry(e.package.clone())
            .or_default()
            .entry(e.type_id.name())
            .or_default() += 1;
        let copies = c.copies(e);
        if e.game.is_some() {
            row.overrides_game += 1;
        }
        if c.shared(e) {
            row.conflicts += 1;
            let wins = copies[0] == i;
            if wins {
                row.wins += 1;
            }
            if copies.iter().all(|&j| c.entries[j].hash == e.hash) {
                row.identical += 1;
            }
            let others = with.entry(e.package.clone()).or_default();
            for &j in copies.iter().filter(|&&j| j != i) {
                let other = others.entry(c.entries[j].package.clone()).or_default();
                other.0 += 1;
                other.1 += u32::from(wins);
            }
        } else if e.game.is_none() {
            row.adds += 1;
        }
    }
    let packages = order
        .into_iter()
        .map(|path| {
            let mut row = rows.remove(&path).expect("a row per package");
            let mut t: Vec<api::TypeCount> = types
                .remove(&path)
                .unwrap_or_default()
                .into_iter()
                .map(|(type_name, count)| api::TypeCount { type_name, count })
                .collect();
            t.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.type_name.cmp(&b.type_name)));
            row.types = t;
            let mut w: Vec<api::ModOverlap> = with
                .remove(&path)
                .unwrap_or_default()
                .into_iter()
                .map(|(path, (keys, wins))| api::ModOverlap { path, keys, wins })
                .collect();
            w.sort_by(|a, b| b.keys.cmp(&a.keys).then_with(|| a.path.cmp(&b.path)));
            row.with = w;
            row
        })
        .collect();
    Ok(api::Mods { packages })
}

/// What the package at `path` adds, overrides in the game and shares with other mods, at most
/// `limit` keys of each.
pub fn package(index: &Index, scan: &At<Copies>, path: &str, limit: usize) -> Result<api::ModDetail> {
    let c = Copies::at(index, scan)?;
    let mut out = api::ModDetail {
        path: path.to_owned(),
        adds: Vec::new(),
        overrides_game: Vec::new(),
        conflicts: Vec::new(),
        more: api::ModMore::default(),
    };
    let mut found = false;
    for (i, e) in c.entries.iter().enumerate() {
        if e.package != path {
            continue;
        }
        found = true;
        let copies = c.copies(e);
        let (list, more) = if c.shared(e) {
            (&mut out.conflicts, &mut out.more.conflicts)
        } else if e.game.is_some() {
            (&mut out.overrides_game, &mut out.more.overrides_game)
        } else {
            (&mut out.adds, &mut out.more.adds)
        };
        if list.len() >= limit {
            *more += 1;
            continue;
        }
        let rank = copies.iter().position(|&j| j == i).unwrap_or(0);
        let beneath = match copies.get(rank + 1) {
            Some(&j) => Some(api::ModCopy {
                package: c.entries[j].package.clone(),
                layer: api::Layer::User,
                hash: hex(&c.entries[j].hash),
            }),
            None => e.game.as_ref().map(|(package, hash)| api::ModCopy {
                package: package.clone(),
                layer: api::Layer::Game,
                hash: hex(hash),
            }),
        };
        let query = index.key_of(e.type_id, e.scope, e.instance, e.resource)?;
        let hash = hex(&e.hash);
        list.push(api::ModKey {
            key: query.to_string(),
            name: index.name_of(&query)?,
            type_name: e.type_id.name(),
            wins: rank == 0,
            winner: (rank != 0).then(|| c.entries[copies[0]].package.clone()),
            same_as_beneath: beneath.as_ref().is_some_and(|b| b.hash.is_some() && b.hash == hash),
            beneath,
            hash,
        });
    }
    if !found {
        bail!(NotFound(format!("no user package {path} is loaded")));
    }
    Ok(out)
}

/// The keys two or more mods carry, the ones whose copies differ first, at most `limit`.
pub fn conflicts(index: &Index, scan: &At<Copies>, limit: usize) -> Result<api::Conflicts> {
    let c = Copies::at(index, scan)?;
    let mut shared: Vec<(&Key, &[usize], bool)> = c.conflicting().collect();
    // Differing copies first, then by type and key, so pages are stable.
    shared.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(b.0)));
    let identical = shared.iter().filter(|s| s.2).count() as u32;
    let more = shared.len().saturating_sub(limit) as u32;
    let items = shared
        .into_iter()
        .take(limit)
        .map(|(_, copies, same)| c.item(index, copies, same))
        .collect::<Result<_>>()?;
    Ok(api::Conflicts { items, more, identical })
}
