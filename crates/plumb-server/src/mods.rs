//! Installed mods as packages: what each adds and overrides, and where they collide.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_db::scan::is_user_game_data;
use plumb_db::{Index, Layer, UserEntry};

use crate::cache::At;
use crate::workspace::NotFound;

pub(crate) type Key = (u32, i64, u32, u32);

/// The key copies collide on, as the index stores it: local resources by their file's local
/// group, bundles' too.
pub(crate) fn key(e: &UserEntry) -> Key {
    (e.type_id.0, e.scope, e.instance, e.resource)
}

/// Whether `copies` copies of `e`'s key in different mods make a conflict: whenever there are two
/// or more, except for the keys the game reads per package.
pub(crate) fn counts_as_conflict(e: &UserEntry, copies: usize) -> bool {
    copies > 1 && !plumb_db::read_per_package(e.type_id, e.scope, e.instance)
}

fn hex(h: &Option<[u8; 16]>) -> Option<String> {
    h.map(|h| plumb_core::hash::to_hex(&h))
}

/// The user entries, each package's first copy of a key only, and the copies of each key,
/// the one in use first. A copy whose contents couldn't be read is never in use, as in the
/// index's winners: those copies come after the readable ones, and only readable copies compete
/// to be in use and make conflicts.
pub struct Copies {
    pub(crate) entries: Vec<UserEntry>,
    pub(crate) by_key: HashMap<Key, Vec<usize>>,
    /// Each user package's file size in bytes.
    pub(crate) sizes: HashMap<String, u64>,
    /// The keys two or more packages carry in copies that differ.
    pub differing: u32,
    /// The mods list, made on the first request of the generation.
    list: OnceLock<api::Mods>,
}

impl Copies {
    /// The scan in `scan`, made once per index generation.
    pub fn at(index: &Index, scan: &At<Self>) -> Result<Arc<Self>> {
        scan.get(|| Self::read(index))
    }

    pub(crate) fn read(index: &Index) -> Result<Self> {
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
            copies.sort_by_key(|&i| (entries[i].hash.is_none(), std::cmp::Reverse(entries[i].position)));
        }
        let mut c = Self {
            entries,
            by_key,
            sizes,
            differing: 0,
            list: OnceLock::new(),
        };
        c.differing = c.conflicting().filter(|(_, _, identical)| !identical).count() as u32;
        c
    }

    /// Every copy of `e`'s key, readable ones first.
    pub(crate) fn copies(&self, e: &UserEntry) -> &[usize] {
        &self.by_key[&key(e)]
    }

    /// The readable copies of `e`'s key, the one in use first.
    pub(crate) fn live(&self, e: &UserEntry) -> &[usize] {
        self.readable(self.copies(e))
    }

    /// The readable ones of `copies`, which come first.
    fn readable<'a>(&self, copies: &'a [usize]) -> &'a [usize] {
        let n = copies.iter().take_while(|&&i| self.entries[i].hash.is_some()).count();
        &copies[..n]
    }

    /// The copy of `e`'s key in use, unless none is readable.
    pub(crate) fn winner(&self, e: &UserEntry) -> Option<usize> {
        self.live(e).first().copied()
    }

    /// Whether `e` is a copy in a conflict between mods.
    fn shared(&self, e: &UserEntry) -> bool {
        e.hash.is_some() && counts_as_conflict(e, self.live(e).len())
    }

    /// The keys that are conflicts, with their readable copies and whether those are all
    /// identical.
    pub(crate) fn conflicting(&self) -> impl Iterator<Item = (&Key, &[usize], bool)> {
        self.by_key.iter().filter_map(|(k, copies)| {
            let live = self.readable(copies);
            let first = &self.entries[*live.first()?];
            if !counts_as_conflict(first, live.len()) {
                return None;
            }
            let identical = live.iter().all(|&i| self.entries[i].hash == first.hash);
            Some((k, live, identical))
        })
    }

    /// The conflict on the key with `copies`, between their readable ones, for the API.
    pub(crate) fn item(&self, index: &Index, copies: &[usize], identical: bool) -> Result<api::Conflict> {
        let copies = self.readable(copies);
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

/// One row per mod, in load order: every user package outside the game's own folders of the
/// user-data root ([`is_user_game_data`]). It is made once per index generation.
pub fn mods(index: &Index, scan: &At<Copies>) -> Result<api::Mods> {
    let c = Copies::at(index, scan)?;
    Ok(c.list.get_or_init(|| c.mod_rows()).clone())
}

impl Copies {
    fn mod_rows(&self) -> api::Mods {
        let c = self;
        let mut order: Vec<String> = Vec::new();
        let mut rows: HashMap<String, api::ModPackage> = HashMap::new();
        for (i, e) in c.entries.iter().enumerate() {
            if is_user_game_data(&e.rel) {
                continue;
            }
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
                }
            });
            row.entries += 1;
            let copies = c.live(e);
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
            } else if e.game.is_none() {
                row.adds += 1;
            }
        }
        let packages = order
            .into_iter()
            .map(|path| rows.remove(&path).expect("a row per package"))
            .collect();
        api::Mods { packages }
    }
}

/// What the package at `path` adds, overrides in the game and shares with other mods, at most
/// `limit` keys of each. Keys that differ from the copy beneath come first, so what the limit cuts
/// off is identical to it unless every key shown differs; the whole list's identical keys are counted.
pub fn package(index: &Index, scan: &At<Copies>, path: &str, limit: usize) -> Result<api::ModDetail> {
    let c = Copies::at(index, scan)?;
    let mut out = api::ModDetail {
        path: path.to_owned(),
        adds: Vec::new(),
        overrides_game: Vec::new(),
        conflicts: Vec::new(),
        more: api::ModMore::default(),
        identical: api::ModMore::default(),
        types: Vec::new(),
        with: Vec::new(),
        lua_no_effect: 0,
    };
    let mut types: BTreeMap<String, u32> = BTreeMap::new();
    let mut with: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    // Adds, game overrides and shared keys, each as (entry, whether it's in use, copy beneath).
    let mut rows: [Vec<(usize, bool, Option<api::ModCopy>)>; 3] = Default::default();
    let mut found = false;
    for (i, e) in c.entries.iter().enumerate() {
        if e.package != path {
            continue;
        }
        found = true;
        *types.entry(e.type_id.name()).or_default() += 1;
        out.lua_no_effect += u32::from(matches!(e.type_id, plumb_core::TypeId::OLUA | plumb_core::TypeId::GLUA));
        if c.shared(e) {
            let wins = c.winner(e) == Some(i);
            for &j in c.live(e).iter().filter(|&&j| j != i) {
                let other = with.entry(c.entries[j].package.clone()).or_default();
                other.0 += 1;
                other.1 += u32::from(wins);
            }
        }
        let copies = c.copies(e);
        let list = if c.shared(e) {
            2
        } else if e.game.is_some() {
            1
        } else {
            0
        };
        let rank = copies.iter().position(|&j| j == i).unwrap_or(0);
        // The copy in use without this one: the next readable copy, else the game's.
        let next = copies[rank + 1..].iter().find(|&&j| c.entries[j].hash.is_some());
        let beneath = match next {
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
        rows[list].push((i, c.winner(e) == Some(i), beneath));
    }
    let same = |e: &UserEntry, beneath: &Option<api::ModCopy>| {
        let hash = hex(&e.hash);
        beneath.as_ref().is_some_and(|b| b.hash.is_some() && b.hash == hash)
    };
    let [adds, game, shared] = rows;
    let lists = [
        (adds, &mut out.adds, &mut out.more.adds, &mut out.identical.adds),
        (
            game,
            &mut out.overrides_game,
            &mut out.more.overrides_game,
            &mut out.identical.overrides_game,
        ),
        (
            shared,
            &mut out.conflicts,
            &mut out.more.conflicts,
            &mut out.identical.conflicts,
        ),
    ];
    for (mut rows, list, more, identical) in lists {
        // Stable, so each half keeps the load order.
        rows.sort_by_key(|(i, _, beneath)| same(&c.entries[*i], beneath));
        *identical = rows
            .iter()
            .filter(|(i, _, beneath)| same(&c.entries[*i], beneath))
            .count() as u32;
        *more = rows.len().saturating_sub(limit) as u32;
        for (i, wins, beneath) in rows.into_iter().take(limit) {
            let e = &c.entries[i];
            let winner = c.winner(e).filter(|_| !wins);
            let query = index.key_of(e.type_id, e.scope, e.instance, e.resource)?;
            let hash = hex(&e.hash);
            list.push(api::ModKey {
                key: query.to_string(),
                name: index.name_of(&query)?,
                type_name: e.type_id.name(),
                wins,
                winner: winner.map(|j| c.entries[j].package.clone()),
                same_as_beneath: same(e, &beneath),
                beneath,
                hash,
            });
        }
    }
    if !found {
        bail!(NotFound(format!("no user package {path} is loaded")));
    }
    out.types = types
        .into_iter()
        .map(|(type_name, count)| api::TypeCount { type_name, count })
        .collect();
    out.types
        .sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.type_name.cmp(&b.type_name)));
    out.with = with
        .into_iter()
        .map(|(path, (keys, wins))| api::ModOverlap { path, keys, wins })
        .collect();
    out.with
        .sort_by(|a, b| b.keys.cmp(&a.keys).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}
