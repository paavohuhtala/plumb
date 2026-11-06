//! User content as packages: every live entry of the user index, with the game's copy of its key
//! beneath it, for per-mod summaries and conflicts.

use anyhow::Result;
use plumb_core::TypeId;

use crate::index::Index;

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
        let mut stmt = self.conn.prepare(
            "SELECT p.path, p.rel, p.position, e.idx, e.type, e.scope, e.instance, e.resource, e.hash,
                    (SELECT gp.path || char(31) || COALESCE(hex(g.hash), '')
                     FROM game.entry g JOIN game.package gp ON gp.id = g.package
                     WHERE gp.role = 'live' AND g.type = e.type AND g.scope = e.scope
                       AND g.instance = e.instance AND g.resource = e.resource
                     ORDER BY gp.position DESC, g.idx LIMIT 1)
             FROM main.entry e JOIN main.package p ON p.id = e.package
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
                game: game.map(|g| {
                    let (path, hash) = g.split_once('\u{1f}').unwrap_or((&g, ""));
                    (path.to_owned(), parse_hex(hash))
                }),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn parse_hex(hex: &str) -> Option<[u8; 16]> {
    let mut out = [0u8; 16];
    if hex.len() != 32 {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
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
}

impl Index {
    /// The winning live copy of every key of `type_id`, user content's over the game's.
    pub fn live_of_type(&self, type_id: TypeId) -> Result<Vec<LiveCopy>> {
        let mut out: Vec<LiveCopy> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &(schema, layer) in self.schemas() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT p.path, w.idx, w.scope, e.instance, e.resource, w.hash
                 FROM {schema}.live_winner w
                 JOIN {schema}.entry e ON e.package = w.package AND e.idx = w.idx
                 JOIN {schema}.package p ON p.id = w.package
                 WHERE w.type = ?1"
            ))?;
            let rows = stmt.query_map([type_id.0], |r| {
                Ok(LiveCopy {
                    layer,
                    path: r.get(0)?,
                    idx: r.get::<_, i64>(1)? as usize,
                    scope: r.get(2)?,
                    instance: r.get(3)?,
                    resource: r.get(4)?,
                    hash: r.get(5)?,
                })
            })?;
            for c in rows {
                let c = c?;
                if seen.insert((c.scope, c.instance, c.resource)) {
                    out.push(c);
                }
            }
        }
        Ok(out)
    }
}
