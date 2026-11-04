//! Queries over an index: the copies of a key, its pack history, and corpus measurements.

use std::cmp::Ordering;

use anyhow::{Result, anyhow, bail};
use plumb_core::TypeId;
use rusqlite::params;

use crate::index::{Index, local_scope};
use crate::scan::Role;

/// A key to look up: `BHAV/7FD46CD0/2042`, optionally with a resource word
/// (`…/2042/1C050000`), `plumb:` in front, and `local:<file stem>` for the group of a package's
/// local resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyQuery {
    pub type_id: TypeId,
    pub group: GroupQuery,
    pub instance: u32,
    /// Every resource word if `None`.
    pub resource: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupQuery {
    Group(u32),
    /// The local group of packages with this lower-cased file stem.
    Local(String),
}

impl std::str::FromStr for KeyQuery {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let parts: Vec<&str> = s.strip_prefix("plumb:").unwrap_or(s).split('/').collect();
        let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16).map_err(|_| anyhow!("{t} is not hex"));
        let (type_token, group, instance, resource) = match parts.as_slice() {
            [t, g, i] => (*t, *g, hex(i)?, None),
            [t, g, i, r] => (*t, *g, hex(i)?, Some(hex(r)?)),
            _ => bail!("{s}: expected TYPE/GROUP/INSTANCE[/RESOURCE]"),
        };
        let type_id = match type_token.as_bytes() {
            [a, b, c, d] => TypeId::fourcc(&[*a, *b, *c, *d]),
            _ => TypeId(hex(type_token)?),
        };
        let group = match group.strip_prefix("local:") {
            Some(stem) => GroupQuery::Local(stem.to_ascii_lowercase()),
            None => GroupQuery::Group(hex(group)?),
        };
        Ok(Self {
            type_id,
            group,
            instance,
            resource,
        })
    }
}

/// Which index a copy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Game,
    User,
}

/// One package's copy of a key.
#[derive(Debug, Clone)]
pub struct Copy {
    pub layer: Layer,
    pub path: String,
    pub pack: String,
    pub pack_order: usize,
    /// The path under the pack's `TSData`.
    pub rel: String,
    pub role: Role,
    pub position: Option<usize>,
    pub resource: u32,
    /// The entry's place in the package's index; a package's first entry for a key wins.
    pub idx: u32,
    pub hash: Option<[u8; 16]>,
}

/// How a user-content index's live packages relate to the game and to each other, counted per
/// package and key.
#[derive(Debug, Clone, Default)]
pub struct OverrideSummary {
    /// Copies of a key the game has too.
    pub overrides: usize,
    /// Of those, the ones identical to the game's winning copy.
    pub identical: usize,
    /// Keys more than one package has.
    pub shared: usize,
    /// Of those, the ones whose copies differ: the load order decides which one the game uses.
    pub conflicting: usize,
}

/// The size of an index.
#[derive(Debug, Clone)]
pub struct Totals {
    pub entries: usize,
    /// Distinct contents.
    pub contents: usize,
    /// Packages by role.
    pub packages: Vec<(String, usize)>,
}

/// A run of packs whose copies of a file hold the same contents for a key; `hash` is `None`
/// where the key is missing from their copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub packs: Vec<String>,
    pub hash: Option<[u8; 16]>,
}

impl Index {
    /// Every copy of `key` in the index and the game index attached beneath it: live ones in
    /// registration order, topmost first, then the others by pack.
    pub fn copies(&self, key: &KeyQuery) -> Result<Vec<Copy>> {
        let mut copies = self.copies_in("main", Layer::User, key)?;
        if self.game {
            copies.extend(self.copies_in("game", Layer::Game, key)?);
        } else {
            copies.iter_mut().for_each(|c| c.layer = Layer::Game);
        }
        copies.sort_by(|a, b| {
            let live = |c: &Copy| c.position.map(|p| (c.layer, p));
            match (live(a), live(b)) {
                // A package's first entry for a key wins.
                (Some(x), Some(y)) => y.cmp(&x).then(a.idx.cmp(&b.idx)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => (a.pack_order, &a.rel, a.idx).cmp(&(b.pack_order, &b.rel, b.idx)),
            }
        });
        Ok(copies)
    }

    fn copies_in(&self, schema: &str, layer: Layer, key: &KeyQuery) -> Result<Vec<Copy>> {
        let scope: i64 = match &key.group {
            GroupQuery::Group(g) => i64::from(*g),
            GroupQuery::Local(stem) => local_scope(stem),
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT p.path, p.pack, p.pack_order, p.rel, p.role, p.position, e.resource, e.idx, e.hash
             FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
             WHERE e.type = ?1 AND e.scope = ?2 AND e.instance = ?3 AND (?4 IS NULL OR e.resource = ?4)"
        ))?;
        let rows = stmt.query_map(params![key.type_id.0, scope, key.instance, key.resource], |r| {
            Ok(Copy {
                layer,
                path: r.get(0)?,
                pack: r.get(1)?,
                pack_order: r.get(2)?,
                rel: r.get(3)?,
                role: Role::parse(&r.get::<_, String>(4)?).unwrap_or(Role::Live),
                position: r.get(5)?,
                resource: r.get(6)?,
                idx: r.get(7)?,
                hash: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How this user-content index's live packages override the attached game index and each
    /// other.
    pub fn override_summary(&self) -> Result<OverrideSummary> {
        if !self.game {
            bail!("no game index attached");
        }
        let (overrides, identical): (usize, Option<usize>) = self.conn.query_row(
            "WITH u AS (
                 SELECT DISTINCT e.package, e.type, e.scope, e.instance, e.resource, e.hash
                 FROM main.entry e JOIN main.package p ON p.id = e.package WHERE p.role = 'live'),
             g AS (
                 SELECT e.type, e.scope, e.instance, e.resource, e.hash,
                        ROW_NUMBER() OVER (PARTITION BY e.type, e.scope, e.instance, e.resource
                                           ORDER BY p.position DESC, e.idx) AS n
                 FROM game.entry e JOIN game.package p ON p.id = e.package
                 WHERE p.role = 'live' AND (e.type, e.scope, e.instance, e.resource) IN
                       (SELECT type, scope, instance, resource FROM u))
             SELECT COUNT(*), SUM(u.hash = g.hash) FROM u JOIN g ON g.n = 1 AND g.type = u.type
                 AND g.scope = u.scope AND g.instance = u.instance AND g.resource = u.resource",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (shared, conflicting): (usize, Option<usize>) = self.conn.query_row(
            "SELECT COUNT(*), SUM(contents > 1) FROM (
                 SELECT COUNT(DISTINCT e.package) AS packages, COUNT(DISTINCT e.hash) AS contents
                 FROM main.entry e JOIN main.package p ON p.id = e.package WHERE p.role = 'live'
                 GROUP BY e.type, e.scope, e.instance, e.resource HAVING packages > 1)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(OverrideSummary {
            overrides,
            identical: identical.unwrap_or(0),
            shared,
            conflicting: conflicting.unwrap_or(0),
        })
    }

    /// The packs with a copy of the file at `rel` (`Res/Objects/objects.package`) in the game
    /// index, in pack order.
    pub fn packs_with(&self, rel: &str) -> Result<Vec<String>> {
        let schema = if self.game { "game" } else { "main" };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT pack FROM {schema}.package WHERE rel = ?1 ORDER BY pack_order"
        ))?;
        let rows = stmt.query_map([rel], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many keys of the file at `rel` have 1, 2, … distinct contents across the packs' copies.
    pub fn versions_by_count(&self, rel: &str) -> Result<Vec<(usize, usize)>> {
        let mut stmt = self.conn.prepare(
            "SELECT n, COUNT(*) FROM (
                 SELECT COUNT(DISTINCT e.hash) AS n
                 FROM entry e JOIN package p ON p.id = e.package
                 WHERE p.rel = ?1
                 GROUP BY e.type, e.scope, e.instance, e.resource)
             GROUP BY n ORDER BY n",
        )?;
        let rows = stmt.query_map([rel], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn totals(&self) -> Result<Totals> {
        let count = |sql: &str| self.conn.query_row(sql, [], |r| r.get::<_, usize>(0));
        let mut stmt = self
            .conn
            .prepare("SELECT role, COUNT(*) FROM package GROUP BY role ORDER BY role")?;
        let roles = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(Totals {
            entries: count("SELECT COUNT(*) FROM entry")?,
            contents: count("SELECT COUNT(*) FROM content")?,
            packages: roles.collect::<rusqlite::Result<_>>()?,
        })
    }
}

/// The history of one key in the file at `rel`, given its copies and the packs with a copy of
/// the file: consecutive packs with the same contents are one version.
pub fn history(copies: &[Copy], rel: &str, resource: u32, packs: &[String]) -> Vec<Version> {
    let mut versions: Vec<Version> = Vec::new();
    for pack in packs {
        let hash = copies
            .iter()
            .filter(|c| c.rel == rel && c.resource == resource && &c.pack == pack)
            .min_by_key(|c| c.idx)
            .and_then(|c| c.hash);
        match versions.last_mut() {
            Some(v) if v.hash == hash => v.packs.push(pack.clone()),
            _ => versions.push(Version {
                packs: vec![pack.clone()],
                hash,
            }),
        }
    }
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        let k: KeyQuery = "plumb:BHAV/7FD46CD0/2042".parse().unwrap();
        assert_eq!(
            k,
            KeyQuery {
                type_id: TypeId::BHAV,
                group: GroupQuery::Group(0x7FD4_6CD0),
                instance: 0x2042,
                resource: None
            }
        );
        let k: KeyQuery = "4C697E5A/local:Foo/1/1C050000".parse().unwrap();
        assert_eq!(
            (k.type_id, k.group, k.resource),
            (TypeId::MMAT, GroupQuery::Local("foo".into()), Some(0x1C05_0000))
        );
        assert!("BHAV/1".parse::<KeyQuery>().is_err());
    }
}
