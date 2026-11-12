//! The effective view of one index, brought up to date in every write: the winning live copy of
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
-- the first entry with the key. An entry whose contents can't be read never wins. Queries for a
-- key's winner, and for the winners of a type or a group, read this table alone: it holds the
-- key, the entry (package, idx) and its hash and decompressed size.
CREATE TABLE {schema}.live_winner (
    type INTEGER NOT NULL,
    scope INTEGER NOT NULL,
    instance INTEGER NOT NULL,
    resource INTEGER NOT NULL,
    package INTEGER NOT NULL,
    idx INTEGER NOT NULL,
    hash BLOB NOT NULL,
    size INTEGER NOT NULL,
    PRIMARY KEY (type, scope, instance, resource)
) WITHOUT ROWID;
CREATE INDEX {schema}.live_winner_entry ON live_winner (package, idx);
CREATE INDEX {schema}.live_winner_hash ON live_winner (hash);
CREATE INDEX {schema}.live_winner_scope ON live_winner (scope);
-- The number of keys of each type in `live_winner`.
CREATE TABLE {schema}.live_type (type INTEGER PRIMARY KEY, keys INTEGER NOT NULL);
-- A reference a winning copy makes: `ref` joined with `live_winner`, with the referring entry's
-- group as `from_scope`.
CREATE TABLE {schema}.live_ref (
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
CREATE INDEX {schema}.live_ref_target ON live_ref (type, instance, scope, from_scope);
";

/// The types that make references.
const REFERRING: [TypeId; 4] = [TypeId::BHAV, TypeId::TTAB, TypeId::OBJF, TypeId::OBJD];

/// What the tables were built from: a hash of every live package's row, its id, path, place
/// and file included, and the number of derived contents.
fn fingerprint(conn: &Connection, schema: &str) -> Result<String> {
    let mut rows = Vec::new();
    let mut stmt = conn.prepare(&format!(
        "SELECT id, path, position, size, mtime_ns, file_hash FROM {schema}.package WHERE role = 'live' ORDER BY id"
    ))?;
    let mut query = stmt.query([])?;
    while let Some(r) = query.next()? {
        let (id, path, position, size, mtime): (i64, String, Option<i64>, i64, i64) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
        let file_hash: Option<Vec<u8>> = r.get(5)?;
        rows.extend_from_slice(format!("{id}\0{path}\0{position:?}\0{size}\0{mtime}\0").as_bytes());
        rows.extend(file_hash.unwrap_or_default());
        rows.push(b'\n');
    }
    let derived: i64 = conn.query_row(&format!("SELECT count(*) FROM {schema}.derived"), [], |r| r.get(0))?;
    Ok(format!(
        "{:032x}:{derived}:{}",
        xxhash_rust::xxh3::xxh3_128(&rows),
        crate::derive::DERIVED_VERSION
    ))
}

/// The SQL condition that the key of `row` in the game index (a `live_winner` or `entry` row)
/// has no winning copy in the user index above it, which would hide the game's.
pub(crate) fn not_overridden(row: &str) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM main.live_winner u
                     WHERE u.type = {row}.type AND u.scope = {row}.scope
                       AND u.instance = {row}.instance AND u.resource = {row}.resource)"
    )
}

/// Creates the tables, empty.
pub(crate) fn create(conn: &Connection, schema: &str) -> Result<()> {
    conn.execute_batch(&TABLES.replace("{schema}", schema))?;
    Ok(())
}

/// Rebuilds the tables if the index changed since they were built, in the caller's
/// transaction, and then the statistics the query planner reads: without them it can't tell
/// the user index's tables from the game index's, many times larger, and joins them the wrong
/// way round.
pub(crate) fn ensure(conn: &Connection, schema: &str) -> Result<()> {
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
        // Sampled: exact counts don't change a plan.
        conn.execute_batch(&format!("PRAGMA analysis_limit = 1000; ANALYZE {schema};"))?;
    }
    Ok(())
}

fn rebuild(conn: &Connection, schema: &str) -> Result<()> {
    let tx = conn;
    // Live packages first, so only their entries are read. The bare columns come from the row
    // with the highest place; the groups come out in key order, the table's.
    tx.execute_batch(&format!(
        "DELETE FROM {schema}.live_winner;
         INSERT INTO {schema}.live_winner (type, scope, instance, resource, package, idx, hash, size)
         SELECT type, scope, instance, resource, package, idx, hash, size FROM (
             SELECT e.type, e.scope, e.instance, e.resource, e.package, e.idx, e.hash, e.size,
                    MAX(p.position * 1048576 - e.idx)
             FROM {schema}.package p CROSS JOIN {schema}.entry e ON e.package = p.id
             WHERE p.role = 'live' AND e.hash IS NOT NULL
             GROUP BY e.type, e.scope, e.instance, e.resource
         );
         DELETE FROM {schema}.live_type;
         INSERT INTO {schema}.live_type SELECT type, count(*) FROM {schema}.live_winner GROUP BY type;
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use plumb_core::TypeId;

    use crate::Index;
    use crate::query::Layer;
    use crate::testing::{key, live, package, scratch};

    const GROUP: u32 = 0x7F00_0001;

    fn counts(index: &Index) -> Vec<(String, usize)> {
        let counts = index.live_type_counts().unwrap();
        counts.into_iter().map(|(t, n)| (t.name(), n)).collect()
    }

    /// The live tables follow the load order within an index and user content over the game,
    /// and a write that changes nothing leaves them alone.
    #[test]
    fn winners_and_counts_layer_user_content_over_the_game() {
        let dir = scratch("live");
        let (base, ep, fix) = (
            dir.join("game/base.package"),
            dir.join("game/ep.package"),
            dir.join("user/fix.package"),
        );
        package(
            &base,
            &[
                (key(TypeId::OBJD, GROUP, 1), b"one".to_vec()),
                (key(TypeId::OBJD, GROUP, 2), b"two".to_vec()),
                (key(TypeId::BHAV, GROUP, 0x1000), b"tree".to_vec()),
            ],
        );
        package(&ep, &[(key(TypeId::OBJD, GROUP, 1), b"one again".to_vec())]);
        package(
            &fix,
            &[
                (key(TypeId::OBJD, GROUP, 2), b"two fixed".to_vec()),
                (key(TypeId::STR, GROUP, 0x12D), b"strings".to_vec()),
            ],
        );
        let set = [live(&base, "Base", 0), live(&ep, "EP1", 1)];
        let game_db = dir.join("game.db");
        let mut game = Index::open_writer(&game_db).unwrap();
        game.update(&set).unwrap();
        let winner = game.winner(TypeId::OBJD, GROUP.into(), 1, 0).unwrap().unwrap();
        assert!(winner.path.ends_with("ep.package"), "the later package wins");
        assert_eq!(counts(&game), [("BHAV".to_owned(), 1), ("OBJD".to_owned(), 2)]);
        let analyzed: i64 = game
            .conn
            .query_row("SELECT count(*) FROM sqlite_stat1 WHERE tbl = 'live_winner'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(analyzed > 0, "the planner has statistics");

        // Nothing changed, so nothing is rebuilt: a count changed by hand stays until it is.
        game.conn
            .execute("UPDATE live_type SET keys = 7 WHERE type = ?1", [TypeId::BHAV.0])
            .unwrap();
        game.update(&set).unwrap();
        assert_eq!(counts(&game)[0], ("BHAV".to_owned(), 7));
        game.conn.execute("DELETE FROM meta WHERE key = 'live'", []).unwrap();
        game.write(|_| Ok(())).unwrap();
        assert_eq!(counts(&game)[0], ("BHAV".to_owned(), 1), "rebuilt");
        drop(game);

        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[live(&fix, crate::scan::USER_PACK, 0)]).unwrap();
        assert_eq!(
            counts(&user),
            [("BHAV".to_owned(), 1), ("OBJD".to_owned(), 2), ("STR#".to_owned(), 1)],
            "an override counts once"
        );
        let objects = user.live_of_type(TypeId::OBJD).unwrap();
        let found: Vec<_> = objects.iter().map(|c| (c.layer, c.instance)).collect();
        assert_eq!(found, [(Layer::User, 2), (Layer::Game, 1)]);
        assert_eq!(objects[0].size, Some(9));
        let winner = user.winner(TypeId::OBJD, GROUP.into(), 2, 0).unwrap().unwrap();
        assert_eq!((winner.layer, winner.schema), (Layer::User, "main"));
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
