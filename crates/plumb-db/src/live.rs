//! The effective view of one index, kept up to date after each update: the winning live copy of
//! every key, and the references those copies make with the group each is made from. Reference
//! queries then find a tree's callers by index lookups, where the per-content `ref` table alone
//! would have them read every copy of every content naming the same instance (a private
//! instance like 0x1000 is called from nearly every object).

use std::collections::HashMap;

use anyhow::Result;
use plumb_core::TypeId;
use rusqlite::{Connection, OptionalExtension, params};

const TABLES: &str = "
-- The winning live copy of each key in this index, by load order: the highest position, then
-- the first entry with the key.
CREATE TABLE IF NOT EXISTS {schema}.live_winner (
    package INTEGER NOT NULL,
    idx INTEGER NOT NULL,
    type INTEGER NOT NULL,
    scope INTEGER NOT NULL,
    hash BLOB NOT NULL,
    PRIMARY KEY (package, idx)
) WITHOUT ROWID;
-- A reference a winning copy makes: `ref` joined with `live_winner`, with the referring entry's
-- group as `from_scope`.
CREATE TABLE IF NOT EXISTS {schema}.live_ref (
    type INTEGER NOT NULL,
    instance INTEGER NOT NULL,
    scope INTEGER NOT NULL,
    from_scope INTEGER NOT NULL,
    package INTEGER NOT NULL,
    idx INTEGER NOT NULL,
    site INTEGER NOT NULL,
    via TEXT NOT NULL,
    sub INTEGER
);
CREATE INDEX IF NOT EXISTS {schema}.live_ref_target ON live_ref (type, instance, scope, from_scope);
";

/// The types that make references.
const REFERRING: [TypeId; 4] = [TypeId::BHAV, TypeId::TTAB, TypeId::OBJF, TypeId::OBJD];

/// What the tables were built from: the live packages' order and dates, and the derived
/// contents.
fn fingerprint(conn: &Connection, schema: &str) -> Result<String> {
    Ok(conn.query_row(
        &format!(
            "SELECT count(*) || ':' || total(id * position) || ':' || total(mtime) || ':' ||
                    (SELECT count(*) FROM {schema}.derived)
             FROM {schema}.package WHERE role = 'live'"
        ),
        [],
        |r| r.get(0),
    )?)
}

/// Builds the tables if the index changed since they were built.
pub(crate) fn ensure(conn: &Connection, schema: &str) -> Result<()> {
    conn.execute_batch(&TABLES.replace("{schema}", schema))?;
    let built: Option<String> = conn
        .query_row(
            &format!("SELECT value FROM {schema}.meta WHERE key = 'live'"),
            [],
            |r| r.get(0),
        )
        .optional()?;
    let now = fingerprint(conn, schema)?;
    if built.as_deref() != Some(now.as_str()) {
        rebuild(conn, schema)?;
        conn.execute(
            &format!("INSERT OR REPLACE INTO {schema}.meta (key, value) VALUES ('live', ?1)"),
            [now],
        )?;
    }
    Ok(())
}

fn rebuild(conn: &Connection, schema: &str) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    // Live packages first, so only their entries are read.
    tx.execute_batch(&format!(
        "DELETE FROM {schema}.live_winner;
         INSERT INTO {schema}.live_winner
         SELECT package, idx, type, scope, hash FROM (
             SELECT e.package, e.idx, e.type, e.scope, e.hash, MAX(p.position * 1048576 - e.idx)
             FROM {schema}.package p CROSS JOIN {schema}.entry e ON e.package = p.id
             WHERE p.role = 'live' AND e.hash IS NOT NULL
             GROUP BY e.type, e.scope, e.instance, e.resource
         ) ORDER BY package, idx;
         DELETE FROM {schema}.live_ref;"
    ))?;
    // Joined in memory: looking up each winner's references by hash is far slower.
    type Ref = (u32, u32, u8, u32, String, Option<u32>);
    let mut refs: HashMap<[u8; 16], Vec<Ref>> = HashMap::new();
    {
        let mut stmt = tx.prepare(&format!(
            "SELECT hash, type, instance, scope, site, via, sub FROM {schema}.ref"
        ))?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            refs.entry(r.get(0)?)
                .or_default()
                .push((r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?));
        }
    }
    {
        let types = REFERRING.iter().map(|t| t.0.to_string()).collect::<Vec<_>>().join(", ");
        let mut winners = tx.prepare(&format!(
            "SELECT hash, scope, package, idx FROM {schema}.live_winner WHERE type IN ({types})"
        ))?;
        let mut add = tx.prepare(&format!(
            "INSERT INTO {schema}.live_ref (type, instance, scope, from_scope, package, idx, site, via, sub)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        ))?;
        let mut rows = winners.query([])?;
        while let Some(r) = rows.next()? {
            let hash: [u8; 16] = r.get(0)?;
            let (from, package, idx): (i64, i64, i64) = (r.get(1)?, r.get(2)?, r.get(3)?);
            for (type_id, instance, scope, site, via, sub) in refs.get(&hash).into_iter().flatten() {
                add.execute(params![type_id, instance, scope, from, package, idx, site, via, sub])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}
