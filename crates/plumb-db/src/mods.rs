//! User content as packages: every live entry of the user index, with the game's copy of its key
//! beneath it, for per-mod summaries and conflicts.

use anyhow::Result;
use plumb_core::TypeId;

use crate::index::Index;

/// Name maps (NmaP), read from the package whose resources they name.
const NAME_MAP: TypeId = TypeId::fourcc(b"NmaP");

/// The `0xCDB467B8` record of a package's identity: group 3, instance 1.
const PACKAGE_INFO: (TypeId, i64, u32) = (TypeId(0xCDB4_67B8), 3, 1);

/// Whether the game reads the key from each package on its own and never through the effective
/// view, so copies in different packages don't override each other: NmaP name maps and the
/// `0xCDB467B8` package record (docs/research/r3-resource-loading.md, "Types that don't override
/// by key").
pub fn read_per_package(type_id: TypeId, scope: i64, instance: u32) -> bool {
    type_id == NAME_MAP || (type_id, scope, instance) == PACKAGE_INFO
}

/// The SQL condition of [`read_per_package`] over the entry `e`.
pub(crate) fn read_per_package_sql() -> String {
    format!(
        "(e.type = {} OR (e.type = {} AND e.scope = {} AND e.instance = {}))",
        NAME_MAP.0, PACKAGE_INFO.0.0, PACKAGE_INFO.1, PACKAGE_INFO.2
    )
}

/// One live entry of a user package.
#[derive(Debug, Clone)]
pub struct UserEntry {
    pub package: String,
    /// The package's path under the user folder.
    pub rel: String,
    /// Its place in the user load order; later wins.
    pub position: i64,
    pub idx: i64,
    pub type_id: TypeId,
    pub scope: i64,
    pub instance: u32,
    pub resource: u32,
    pub hash: Option<[u8; 16]>,
    /// The winning game copy of the same key: its package and hash.
    pub game: Option<(String, Option<[u8; 16]>)>,
}

impl Index {
    /// Every live entry of the user index but package directories, in load order from the
    /// first package; empty without a game index beneath it.
    pub fn user_entries(&self) -> Result<Vec<UserEntry>> {
        if !self.game {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT p.path, p.rel, p.position, e.idx, e.type, e.scope, e.instance, e.resource, e.hash, gp.path, w.hash
             FROM main.package p CROSS JOIN main.entry e ON e.package = p.id
             LEFT JOIN game.live_winner w ON w.type = e.type AND w.scope = e.scope
                                          AND w.instance = e.instance AND w.resource = e.resource
             LEFT JOIN game.package gp ON gp.id = w.package
             WHERE p.role = 'live' AND e.type != ?1
             ORDER BY p.position, e.idx",
        )?;
        let rows = stmt.query_map([TypeId::DIR.0], |r| {
            let game: Option<String> = r.get(9)?;
            Ok(UserEntry {
                package: r.get(0)?,
                rel: r.get(1)?,
                position: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                idx: r.get(3)?,
                type_id: TypeId(r.get(4)?),
                scope: r.get(5)?,
                instance: r.get(6)?,
                resource: r.get(7)?,
                hash: r.get(8)?,
                game: game
                    .map(|path| Ok::<_, rusqlite::Error>((path, r.get(10)?)))
                    .transpose()?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// A winning live copy, as `live_winner` records it with its key.
#[derive(Debug, Clone)]
pub struct LiveCopy {
    pub layer: crate::Layer,
    pub path: String,
    pub idx: usize,
    pub scope: i64,
    pub instance: u32,
    pub resource: u32,
    pub hash: [u8; 16],
    /// The decompressed size.
    pub size: Option<u32>,
}

impl Index {
    /// The winning live copy of every key of `type_id`, user content's over the game's, each
    /// layer's in key order.
    pub fn live_of_type(&self, type_id: TypeId) -> Result<Vec<LiveCopy>> {
        let mut out: Vec<LiveCopy> = Vec::new();
        for &(schema, layer) in self.schemas() {
            // A game copy loses to a user copy of its key.
            let upper = if schema == "game" {
                format!(" AND {}", crate::live::not_overridden("w"))
            } else {
                String::new()
            };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT p.path, w.idx, w.scope, w.instance, w.resource, w.hash, w.size
                 FROM {schema}.live_winner w JOIN {schema}.package p ON p.id = w.package
                 WHERE w.type = ?1{upper}"
            ))?;
            let rows = stmt.query_map([type_id.0], |r| {
                Ok(LiveCopy {
                    layer,
                    path: r.get(0)?,
                    idx: r.get(1)?,
                    scope: r.get(2)?,
                    instance: r.get(3)?,
                    resource: r.get(4)?,
                    hash: r.get(5)?,
                    size: r.get(6)?,
                })
            })?;
            for c in rows {
                out.push(c?);
            }
        }
        Ok(out)
    }
}

impl Index {
    /// The number of keys of each type with a winning live copy, user content's and the game's
    /// together, by type.
    pub fn live_type_counts(&self) -> Result<Vec<(TypeId, usize)>> {
        let mut counts: std::collections::BTreeMap<u32, usize> = std::collections::BTreeMap::new();
        let mut add = |sql: &str, sign: i64| -> Result<()> {
            let mut stmt = self.conn.prepare_cached(sql)?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (type_id, n) = row?;
                let count = counts.entry(type_id).or_default();
                *count = count.saturating_add_signed((sign * n) as isize);
            }
            Ok(())
        };
        add("SELECT type, keys FROM main.live_type", 1)?;
        if self.game {
            // The game's winners, but those whose key user content overrides.
            add("SELECT type, keys FROM game.live_type", 1)?;
            add(
                "SELECT w.type, count(*) FROM main.live_winner u
                 JOIN game.live_winner w ON w.type = u.type AND w.scope = u.scope
                                        AND w.instance = u.instance AND w.resource = u.resource
                 GROUP BY w.type",
                -1,
            )?;
        }
        Ok(counts
            .into_iter()
            .filter(|&(_, n)| n > 0)
            .map(|(t, n)| (TypeId(t), n))
            .collect())
    }
}
