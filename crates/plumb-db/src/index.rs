//! Building and updating an index: one SQLite database holding every package of a set, its
//! entries and the hash of every entry's decompressed contents.
//!
//! An index is opened either to read ([`Index::open`]) or to write ([`Index::open_writer`]).
//! Readers never write: an index that is missing or of another version is an
//! [`IndexNeedsRebuild`] error for them. A writer brings the schema up to date and makes each
//! [`Index::write`] one transaction, the live tables included, so a reader sees an index as it was
//! before a refresh or after it. A writer builds an index that is missing or of another version
//! beside it, at `<name>.new`, and moves it into place when its first write commits.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use plumb_core::{Package, TypeId};
use rayon::prelude::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::scan::Found;

/// Bump when the schema or what is stored changes; an index of another version is rebuilt.
pub(crate) const SCHEMA_VERSION: i64 = 9;

/// How long a reader waits for a lock: in WAL mode only a checkpoint or recovery holds one.
const READ_BUSY: Duration = Duration::from_secs(5);
/// How long a writer waits for another writer's refresh to commit.
const WRITE_BUSY: Duration = Duration::from_secs(30);
/// The page cache of each index a connection reads, in KiB: the daemon keeps its connections,
/// and the queries for a type or a group visit pages all over the tables.
const READ_CACHE_KIB: i64 = 32 * 1024;
/// Statements a connection keeps prepared: one per query and schema.
const STATEMENT_CACHE: usize = 128;
/// The page cache of a writer, in KiB. An update inserts millions of entries keyed by hash in
/// no order, so the tables' pages are needed again and again; with SQLite's 2 MB default a
/// game build spends most of its time reading them back.
const WRITE_CACHE_KIB: i64 = 256 * 1024;
/// The most packages an update reads at once. Past this the readers wait on the disk and on the
/// one thread writing what they read.
const MAX_READERS: usize = 8;

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- Every package of the set. position: the place in registration order among live packages,
-- the last registered winning. mtime_ns: the modification time, in nanoseconds since the Unix
-- epoch. created: the DBPF header's created-date field, NULL if the header can't be read.
-- file_hash: the whole file's xxh3-128. entries: how many entries it has. error: why the
-- package couldn't be read, its entries then left out; the next update reads it again.
-- provenance, confidence, evidence (signal names, space-separated): where a game package comes
-- from (provenance.rs); NULL for user content, whose game folders are judged when read (query.rs).
CREATE TABLE package (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    pack TEXT NOT NULL,
    pack_order INTEGER NOT NULL,
    rel TEXT NOT NULL,
    role TEXT NOT NULL,
    position INTEGER,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    created INTEGER,
    file_hash BLOB,
    entries INTEGER NOT NULL,
    provenance TEXT,
    confidence TEXT,
    evidence TEXT,
    error TEXT
);
-- File stems that local-group (0xFFFFFFFF and 0xFFFFFFFE) resources are keyed by.
CREATE TABLE local_group (scope INTEGER PRIMARY KEY, stem TEXT NOT NULL UNIQUE);
CREATE TABLE content (hash BLOB PRIMARY KEY, type INTEGER NOT NULL, size INTEGER NOT NULL) WITHOUT ROWID;
-- idx: the entry's place in its package's index; of two entries with one key the first wins.
-- scope: the group, or for a local-group resource, which the game moves to its file's group,
-- its local_group.scope, the same in every index. stored: the size in the package; size: the
-- decompressed size. hash and size: NULL if the contents can't be read.
CREATE TABLE entry (
    package INTEGER NOT NULL REFERENCES package(id) ON DELETE CASCADE,
    idx INTEGER NOT NULL,
    type INTEGER NOT NULL,
    grp INTEGER NOT NULL,
    instance INTEGER NOT NULL,
    resource INTEGER NOT NULL,
    scope INTEGER NOT NULL,
    offset INTEGER NOT NULL,
    stored INTEGER NOT NULL,
    size INTEGER,
    hash BLOB,
    PRIMARY KEY (package, idx)
) WITHOUT ROWID;
-- Pairs of contents of one type whose fields were compared: changes is the number that differ,
-- NULL if either has no fields. The values are read from the contents when shown.
CREATE TABLE diffed (
    id INTEGER PRIMARY KEY,
    old BLOB NOT NULL,
    new BLOB NOT NULL,
    changes INTEGER,
    UNIQUE (old, new)
);
-- Field paths (`price`, `interaction[2].flags`).
CREATE TABLE field (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE);
CREATE TABLE field_change (
    pair INTEGER NOT NULL REFERENCES diffed(id) ON DELETE CASCADE,
    field INTEGER NOT NULL REFERENCES field(id),
    PRIMARY KEY (pair, field)
) WITHOUT ROWID;
CREATE INDEX field_change_field ON field_change (field);
";

/// The entry table's secondary indexes. An index being built gets them once its first update
/// has inserted every entry (or at the end of its first write), which takes a fraction of the
/// time keeping them up row by row does.
const ENTRY_INDEXES: &str = "
CREATE INDEX IF NOT EXISTS entry_key ON entry (type, scope, instance, resource);
CREATE INDEX IF NOT EXISTS entry_hash ON entry (hash);
";

/// An index a reader can't use: it isn't built yet, or another version of Plumb built it.
/// `plumb index update` (or the daemon's refresh) builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexNeedsRebuild {
    pub path: PathBuf,
    /// The schema version found; `None` if there is no index at the path or it can't be read.
    pub found: Option<i64>,
}

impl std::fmt::Display for IndexNeedsRebuild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let path = self.path.display();
        match self.found {
            None => write!(f, "{path} isn't built yet; run plumb index update"),
            Some(_) => write!(
                f,
                "{path} was built by another version of Plumb; run plumb index update to rebuild it"
            ),
        }
    }
}

impl std::error::Error for IndexNeedsRebuild {}

pub struct Index {
    pub(crate) conn: Connection,
    /// Whether a game index is attached as schema `game`, the layer beneath this one.
    pub(crate) game: bool,
    /// Packages opened by [`Index::contents`], kept until [`Index::close_packages`].
    pub(crate) open: crate::xref::OpenPackages,
    /// What a writer needs besides its connection; `None` for a reader.
    writer: Option<Writer>,
}

struct Writer {
    /// The index file.
    path: PathBuf,
    /// Whether the connection is on `<path>.new`, an index being built to replace `path`.
    fresh: bool,
    /// The game index attached, attached again when a fresh index moves into place.
    game: Option<PathBuf>,
    /// Whether a [`Index::write`] transaction is open.
    writing: bool,
}

/// What [`Index::update`] did.
#[derive(Debug, Default)]
pub struct Updated {
    /// Packages read, because they are new or changed.
    pub read: usize,
    pub unchanged: usize,
    pub removed: usize,
    /// Entries of the packages read.
    pub entries: usize,
    /// Packages that couldn't be opened, and entries that couldn't be read.
    pub errors: Vec<String>,
    pub seconds: f64,
}

struct Row {
    idx: u32,
    type_id: u32,
    group: u32,
    instance: u32,
    resource: u32,
    offset: u32,
    stored: u32,
    content: Option<([u8; 16], u32)>,
}

struct ReadPackage {
    found: usize,
    /// The file's stamp as it was read.
    stamp: Stamp,
    file: ReadFile,
}

/// A file's size and modification time in nanoseconds since the Unix epoch: an update reads a
/// package again when its stamp changes.
pub(crate) type Stamp = (u64, i64);

pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((meta.len(), i64::try_from(mtime.as_nanos()).ok()?))
}

/// The package at `path` as it is now: read, unless its stamp changed while it was read, which
/// makes it a package that couldn't be read, read again by the next update.
fn read_stamped(path: &Path) -> (Stamp, ReadFile) {
    let before = stamp(path);
    let file = read_package(path);
    match before {
        Some(before) if stamp(path) == Some(before) => (before, file),
        _ => (
            before.unwrap_or_default(),
            ReadFile::failed("the file changed while it was read".to_owned()),
        ),
    }
}

/// A package file as read: its hash, its header's created date and its entries.
struct ReadFile {
    hash: Option<[u8; 16]>,
    created: Option<u32>,
    rows: Result<Vec<Row>, String>,
}

impl ReadFile {
    fn failed(error: String) -> Self {
        Self {
            hash: None,
            created: None,
            rows: Err(error),
        }
    }
}

/// The schema version of the index in `schema`, `None` if it has none.
fn schema_version(conn: &Connection, schema: &str) -> Option<i64> {
    let value: Option<String> = conn
        .query_row(
            &format!("SELECT value FROM {schema}.meta WHERE key = 'schema'"),
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    value.and_then(|v| v.parse().ok())
}

/// Whether the index in `schema` is one this version reads: its schema and derived tables.
fn check_version(conn: &Connection, schema: &str, path: &Path) -> Result<()> {
    let found = schema_version(conn, schema);
    if found == Some(SCHEMA_VERSION) && crate::derive::current(conn, schema) {
        return Ok(());
    }
    Err(IndexNeedsRebuild {
        path: path.to_owned(),
        found: Some(found.unwrap_or(0)),
    }
    .into())
}

/// A `file:` URI naming `path`, for opening it with URI parameters.
fn file_uri(path: &Path) -> Result<String> {
    let path = std::path::absolute(path)?;
    let path = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !path.starts_with('/') {
        uri.push('/');
    }
    for c in path.chars() {
        match c {
            '%' => uri.push_str("%25"),
            '?' => uri.push_str("%3F"),
            '#' => uri.push_str("%23"),
            c => uri.push(c),
        }
    }
    Ok(uri)
}

/// `<path>.new`, where a writer builds an index to replace the one at `path`.
fn new_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".new");
    PathBuf::from(name)
}

/// The file with `suffix` (`-wal`, `-shm`) appended to `path`.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// A read-write connection to the index at `path`, which must exist.
fn open_write_connection(path: &Path, synchronous: &str) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening {}", path.display()))?;
    conn.busy_timeout(WRITE_BUSY)?;
    conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", synchronous)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "cache_size", -WRITE_CACHE_KIB)?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(conn)
}

impl Index {
    /// Opens the index at `path` to read. The connection is read-only; an index that is missing
    /// or of another version is an [`IndexNeedsRebuild`] error.
    pub fn open(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Err(IndexNeedsRebuild {
                path: path.to_owned(),
                found: None,
            }
            .into());
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("opening {}", path.display()))?;
        conn.busy_timeout(READ_BUSY)?;
        conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
        conn.pragma_update(Some("main"), "cache_size", -READ_CACHE_KIB)?;
        check_version(&conn, "main", path)?;
        Ok(Self {
            conn,
            game: false,
            open: Default::default(),
            writer: None,
        })
    }

    /// Opens the index at `path` to write. One that is missing or of another version is built
    /// at `<path>.new` and replaces it when the first [`write`](Self::write) commits; until then
    /// readers keep seeing what is at `path`.
    pub fn open_writer(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if path.is_file() {
            let conn = open_write_connection(path, "NORMAL")?;
            if schema_version(&conn, "main") == Some(SCHEMA_VERSION) {
                return Ok(Self {
                    conn,
                    game: false,
                    open: Default::default(),
                    writer: Some(Writer {
                        path: path.to_owned(),
                        fresh: false,
                        game: None,
                        writing: false,
                    }),
                });
            }
        }
        let new = new_path(path);
        for file in [with_suffix(&new, "-wal"), with_suffix(&new, "-shm"), new.clone()] {
            if file.exists() {
                std::fs::remove_file(&file)
                    .with_context(|| format!("removing {}, left by an index build", file.display()))?;
            }
        }
        // Nothing reads an index being built, and a build that doesn't finish is thrown away.
        let conn = open_write_connection(&new, "OFF")?;
        conn.execute_batch(SCHEMA)?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema', ?1)",
            [SCHEMA_VERSION.to_string()],
        )?;
        crate::derive::ensure_schema(&conn)?;
        crate::live::create(&conn, "main")?;
        Ok(Self {
            conn,
            game: false,
            open: Default::default(),
            writer: Some(Writer {
                path: path.to_owned(),
                fresh: true,
                game: None,
                writing: false,
            }),
        })
    }

    /// Creates an empty index at `path` if there is none. One of another version is left for
    /// the next update to rebuild.
    pub fn create_if_missing(path: &Path) -> Result<()> {
        if path.is_file() {
            return Ok(());
        }
        Self::open_writer(path)?.write(|_| Ok(()))
    }

    /// Attaches the game index at `path` beneath this one, a user-content index: copies and
    /// contents are then looked up in both, and [`diff_overrides`](Self::diff_overrides) compares
    /// this index's overrides with the game's copies. The game index is attached read-only and
    /// must be of this version.
    pub fn attach_game(&mut self, path: &Path) -> Result<()> {
        if !path.is_file() {
            return Err(IndexNeedsRebuild {
                path: path.to_owned(),
                found: None,
            }
            .into());
        }
        let uri = format!("{}?mode=ro", file_uri(path)?);
        self.conn
            .execute("ATTACH DATABASE ?1 AS game", [&uri])
            .with_context(|| format!("attaching {}", path.display()))?;
        if let Err(e) = check_version(&self.conn, "game", path) {
            self.conn.execute_batch("DETACH DATABASE game")?;
            return Err(e);
        }
        self.conn.pragma_update(Some("game"), "cache_size", -READ_CACHE_KIB)?;
        self.game = true;
        if let Some(writer) = &mut self.writer {
            writer.game = Some(path.to_owned());
        }
        Ok(())
    }

    /// Runs `f` on a snapshot of the index: every query it makes sees the indexes as one
    /// committed state, though a refresh commits meanwhile.
    pub fn read<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        if !self.conn.is_autocommit() {
            return f(self);
        }
        self.conn.execute_batch("BEGIN")?;
        let out = f(self);
        // Ending a read transaction can't lose anything.
        let _ = self.conn.execute_batch("COMMIT");
        out
    }

    /// Runs `f` as one transaction of this writer, and brings the live tables up to date in
    /// it. A write within a write joins it. When a fresh index's first write commits, the index
    /// replaces the one at the writer's path.
    pub fn write<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let nested = match &mut self.writer {
            Some(writer) => std::mem::replace(&mut writer.writing, true),
            None => bail!("the index is open to read"),
        };
        if nested {
            return f(self);
        }
        let out = self.write_transaction(f);
        if let Some(writer) = &mut self.writer {
            writer.writing = false;
        }
        let out = out?;
        if self.writer.as_ref().is_some_and(|w| w.fresh) {
            self.move_into_place()?;
        }
        Ok(out)
    }

    fn write_transaction<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.conn
            .execute_batch("BEGIN IMMEDIATE")
            .context("waiting for another index update to finish")?;
        let out = (|| {
            crate::derive::ensure_schema(&self.conn)?;
            let out = f(self)?;
            self.conn.execute_batch(ENTRY_INDEXES)?;
            crate::live::ensure(&self.conn, "main")?;
            self.record_game()?;
            self.conn.execute_batch("COMMIT")?;
            Ok(out)
        })();
        if out.is_err() && !self.conn.is_autocommit() {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        out
    }

    /// Records which state of the game index's effective view this index was written over: the
    /// game's live fingerprint, or none without a game index attached.
    fn record_game(&self) -> Result<()> {
        if self.game {
            self.conn.execute(
                "INSERT OR REPLACE INTO main.meta (key, value)
                 SELECT 'game', value FROM game.meta WHERE key = 'live'",
                [],
            )?;
        } else {
            self.conn.execute("DELETE FROM main.meta WHERE key = 'game'", [])?;
        }
        Ok(())
    }

    /// Whether this user-content index was last written over the attached game index's
    /// effective view as it is now. A game refresh commits before the user refresh that follows
    /// it, so in between a reader sees the new game index beneath the old user one; this tells
    /// it so. True without a game index attached. Ask within [`read`](Self::read) for an answer
    /// about the snapshot the other queries see.
    pub fn matches_game(&self) -> Result<bool> {
        if !self.game {
            return Ok(true);
        }
        let matches: bool = self
            .conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM main.meta u JOIN game.meta g ON g.key = 'live' AND g.value = u.value
                                WHERE u.key = 'game')",
            )?
            .query_row([], |r| r.get(0))?;
        Ok(matches)
    }

    /// Moves a fresh index from `<path>.new` to the writer's path, and reopens it there.
    fn move_into_place(&mut self) -> Result<()> {
        let Some(writer) = &self.writer else { return Ok(()) };
        let (path, game) = (writer.path.clone(), writer.game.clone());
        let new = new_path(&path);
        // Everything in the WAL goes into the file, synced, before it moves.
        self.conn.pragma_update(None, "synchronous", "NORMAL")?;
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            bail!("{} is in use", new.display());
        }
        let conn = std::mem::replace(&mut self.conn, Connection::open_in_memory()?);
        conn.close().map_err(|(_, e)| e)?;
        self.game = false;
        let wal = with_suffix(&new, "-wal");
        if wal.metadata().is_ok_and(|m| m.len() > 0) {
            bail!("{} wasn't checkpointed", new.display());
        }
        let in_use = || {
            format!(
                "replacing {}: it is in use; stop the daemon (plumb daemon stop) and update again",
                path.display()
            )
        };
        // The journal files beside the old index are the old index's.
        for file in [
            wal,
            with_suffix(&new, "-shm"),
            with_suffix(&path, "-wal"),
            with_suffix(&path, "-shm"),
        ] {
            if file.exists() {
                std::fs::remove_file(&file).with_context(in_use)?;
            }
        }
        std::fs::rename(&new, &path).with_context(in_use)?;
        self.conn = open_write_connection(&path, "NORMAL")?;
        if let Some(writer) = &mut self.writer {
            writer.fresh = false;
        }
        if let Some(game) = game {
            self.attach_game(&game)?;
        }
        Ok(())
    }

    /// Makes the index hold exactly `found`: reads new and changed packages (by size and
    /// modification time) and the ones that couldn't be read before, drops removed ones,
    /// refreshes every package's role and position, and judges where each game package comes
    /// from.
    pub fn update(&mut self, found: &[Found]) -> Result<Updated> {
        self.write(|index| index.update_packages(found))
    }

    fn update_packages(&mut self, found: &[Found]) -> Result<Updated> {
        let start = Instant::now();
        let mut out = Updated::default();
        let tx = &self.conn;
        // Path → (id, stamp, whether it couldn't be read).
        let known: HashMap<String, (i64, Stamp, bool)> = {
            let mut stmt = tx.prepare("SELECT path, id, size, mtime_ns, error IS NOT NULL FROM package")?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, (r.get(1)?, (r.get(2)?, r.get(3)?), r.get(4)?)))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };

        let wanted: HashMap<String, usize> = found.iter().enumerate().map(|(i, f)| (path_key(&f.path), i)).collect();
        for (path, (id, _, _)) in &known {
            if !wanted.contains_key(path) {
                tx.execute("DELETE FROM package WHERE id = ?1", [id])?;
                out.removed += 1;
            }
        }
        let mut to_read = Vec::new();
        for (i, f) in found.iter().enumerate() {
            let key = path_key(&f.path);
            let now = stamp(&f.path);
            match (known.get(&key), now) {
                (Some(&(id, stamp, false)), Some(now)) if stamp == now => {
                    tx.execute(
                        "UPDATE package SET pack = ?2, pack_order = ?3, rel = ?4, role = ?5, position = ?6 WHERE id = ?1",
                        params![id, f.pack, f.pack_order, f.rel, f.role.as_str(), f.position],
                    )?;
                    out.unchanged += 1;
                }
                (Some(&(id, ..)), _) => {
                    tx.execute("DELETE FROM package WHERE id = ?1", [id])?;
                    to_read.push(i);
                }
                (None, _) => to_read.push(i),
            }
        }
        let mut locals = LocalGroups::read(tx, self.game)?;

        // Packages are read in parallel and written here, one at a time.
        let (send, receive) = mpsc::sync_channel::<ReadPackage>(32);
        let readers = rayon::ThreadPoolBuilder::new()
            .num_threads(rayon::current_num_threads().min(MAX_READERS))
            .build()?;
        std::thread::scope(|scope| -> Result<()> {
            scope.spawn(|| {
                readers.install(|| {
                    to_read.par_iter().for_each_with(send, |send, &i| {
                        let (stamp, file) = read_stamped(&found[i].path);
                        let _ = send.send(ReadPackage { found: i, stamp, file });
                    })
                })
            });
            let mut add_package = tx.prepare(
                "INSERT INTO package (path, pack, pack_order, rel, role, position, size, mtime_ns, created, file_hash, entries, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )?;
            let mut add_entry = tx.prepare(
                "INSERT INTO entry (package, idx, type, grp, instance, resource, scope, offset, stored, size, hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let mut add_content = tx.prepare("INSERT OR IGNORE INTO content (hash, type, size) VALUES (?1, ?2, ?3)")?;
            let mut add_local = tx.prepare("INSERT INTO local_group (scope, stem) VALUES (?1, ?2)")?;
            for read in receive {
                let f = &found[read.found];
                let error = read.file.rows.as_ref().err();
                add_package.execute(params![
                    path_key(&f.path),
                    f.pack,
                    f.pack_order,
                    f.rel,
                    f.role.as_str(),
                    f.position,
                    read.stamp.0,
                    read.stamp.1,
                    read.file.created,
                    read.file.hash,
                    read.file.rows.as_ref().map_or(0, Vec::len),
                    error
                ])?;
                let package = tx.last_insert_rowid();
                out.read += 1;
                let rows = match read.file.rows {
                    Ok(rows) => rows,
                    Err(e) => {
                        out.errors.push(format!("{}: {e}", f.path.display()));
                        continue;
                    }
                };
                // Every package, bundles and objects.package included, has a local group.
                let stem = local_stem(&f.path);
                let local = local_scope(&stem);
                if rows.iter().any(|row| is_local(row.group)) && locals.add(local, &stem)? {
                    add_local.execute(params![local, stem])?;
                }
                for row in rows {
                    let scope = if is_local(row.group) {
                        local
                    } else {
                        i64::from(row.group)
                    };
                    if let Some((hash, size)) = row.content {
                        add_content.execute(params![hash, row.type_id, size])?;
                    } else {
                        out.errors
                            .push(format!("{}: entry {} can't be read", f.path.display(), row.idx));
                    }
                    let (hash, size) = row.content.unzip();
                    add_entry.execute(params![
                        package,
                        row.idx,
                        row.type_id,
                        row.group,
                        row.instance,
                        row.resource,
                        scope,
                        row.offset,
                        row.stored,
                        size,
                        hash
                    ])?;
                    out.entries += 1;
                }
            }
            Ok(())
        })?;
        self.conn.execute_batch(ENTRY_INDEXES)?;
        self.classify_provenance()?;
        out.seconds = start.elapsed().as_secs_f64();
        Ok(out)
    }
}

/// The local groups an index and the game index beneath it know, scope → stem.
struct LocalGroups {
    main: HashMap<i64, String>,
    game: HashMap<i64, String>,
}

impl LocalGroups {
    fn read(conn: &Connection, game: bool) -> Result<Self> {
        let read = |schema: &str| -> Result<HashMap<i64, String>> {
            let mut stmt = conn.prepare(&format!("SELECT scope, stem FROM {schema}.local_group"))?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        Ok(Self {
            main: read("main")?,
            game: if game { read("game")? } else { HashMap::new() },
        })
    }

    /// Records that `stem` has local group `scope`: whether it is new to this index. Two stems
    /// with one scope are an error, since their packages' local resources would merge.
    fn add(&mut self, scope: i64, stem: &str) -> Result<bool> {
        for known in [self.main.get(&scope), self.game.get(&scope)].into_iter().flatten() {
            if known != stem {
                bail!("the local groups of {known} and {stem} have the same scope {scope:#x}");
            }
        }
        Ok(self.main.insert(scope, stem.to_owned()).is_none())
    }
}

/// A package file's hash and header, and its entries, every one decompressed and hashed. The
/// compression directory is left out: it describes the package, not a resource. A package whose
/// entries expand past its budget is an error, so none of it is decompressed.
///
/// The file is mapped rather than read: a build reads packages on several threads, and a few
/// game packages are hundreds of megabytes each.
fn read_package(path: &Path) -> ReadFile {
    let hash = |data: &[u8]| Some(xxhash_rust::xxh3::xxh3_128(data).to_le_bytes());
    match Package::open_mapped(path) {
        Ok(package) => ReadFile {
            hash: hash(package.file_bytes()),
            created: Some(package.header.created),
            rows: package
                .check_budget()
                .map(|()| entry_rows(&package))
                .map_err(|e| e.to_string()),
        },
        // A file that isn't a package still has a hash, for telling its copies apart.
        Err(e) => ReadFile {
            hash: std::fs::read(path).ok().and_then(|data| hash(&data)),
            created: None,
            rows: Err(e.to_string()),
        },
    }
}

/// Opens the package at `path` to read resources from, mapped, so reading a few resources of a
/// large package touches only their pages. A package whose entries expand past its budget is an
/// error, so none of it is decompressed.
pub(crate) fn open_package(path: &str) -> Result<Package> {
    let package = Package::open_mapped(path).with_context(|| format!("opening {path}"))?;
    package.check_budget().with_context(|| format!("reading {path}"))?;
    Ok(package)
}

fn entry_rows(package: &Package) -> Vec<Row> {
    package
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.key.type_id != TypeId::DIR)
        .map(|(idx, e)| Row {
            idx: idx as u32,
            type_id: e.key.type_id.0,
            group: e.key.group,
            instance: e.key.instance,
            resource: e.key.resource,
            offset: e.offset,
            stored: e.size,
            content: package
                .read(e)
                .ok()
                .map(|d| (xxhash_rust::xxh3::xxh3_128(&d).to_le_bytes(), d.len() as u32)),
        })
        .collect()
}

/// Whether a stored group is the local group, which the game maps to the package's file group:
/// `0xFFFFFFFF` or `0xFFFFFFFE` (docs/research/r3-resource-loading.md, "Local group
/// `0xFFFFFFFF` and Groups.cache").
pub fn is_local(group: u32) -> bool {
    group >= 0xFFFF_FFFE
}

/// The scope of the local group of packages with file stem `stem`: 62 bits of a hash of the
/// stem above bit 62, so it is the same in every index, positive, and above every group.
pub fn local_scope(stem: &str) -> i64 {
    (1 << 62) | (xxhash_rust::xxh3::xxh3_64(stem.as_bytes()) >> 2) as i64
}

/// The lower-cased file name without `.package` (`foo.bundle` for `foo.bundle.package`):
/// packages with the same one share a local group.
fn local_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    name.strip_suffix(".package").unwrap_or(&name).to_owned()
}

pub(crate) fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use plumb_core::ResourceKey;
    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};

    use super::*;
    use crate::query::{KeyQuery, history};
    use crate::scan::Role;

    fn package(path: &Path, resources: &[(ResourceKey, &[u8])]) {
        let mut writer = PackageWriter::new(IndexFormat::Long);
        for (key, data) in resources {
            writer.add(*key, data, Compression::RefPack).unwrap();
        }
        std::fs::write(path, writer.write().unwrap()).unwrap();
    }

    fn found(path: PathBuf, pack: &'static str, pack_order: usize, role: Role, position: Option<usize>) -> Found {
        Found {
            path,
            pack,
            pack_order,
            rel: "Res/Objects/objects.package".to_owned(),
            role,
            position,
        }
    }

    #[test]
    fn copies_history_and_updates() {
        let dir = std::env::temp_dir().join(format!("plumb-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let objd = ResourceKey::new(TypeId::OBJD, 0x7F03_B3AF, 0x41A7, 0);
        let local = ResourceKey::new(TypeId::STR, u32::MAX, 0x12D, 0);
        let (a, b, c) = (
            dir.join("a/objects.package"),
            dir.join("b/objects.package"),
            dir.join("c/objects.package"),
        );
        for p in [&a, &b, &c] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        }
        package(&a, &[(objd, b"price 350")]);
        package(&b, &[(objd, b"price 350")]);
        package(&c, &[(objd, b"price 299"), (local, b"hello")]);
        let set = [
            found(a, "Base", 0, Role::History, None),
            found(b, "EP1", 1, Role::History, None),
            found(c.clone(), "EP2", 2, Role::Live, Some(0)),
        ];
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        let first = index.update(&set).unwrap();
        assert_eq!((first.read, first.entries), (3, 4));

        let key: KeyQuery = "OBJD/7F03B3AF/41A7".parse().unwrap();
        let copies = index.copies(&key).unwrap();
        assert_eq!(copies[0].pack, "EP2", "the live copy first");
        let packs = index.packs_with("Res/Objects/objects.package").unwrap();
        let versions = history(&copies, "Res/Objects/objects.package", 0, &packs);
        let runs: Vec<_> = versions.iter().map(|v| v.packs.join(",")).collect();
        assert_eq!(runs, ["Base,EP1", "EP2"]);

        // objects.package's local resources are in its file's local group.
        let local_copies = index.copies(&"STR#/local:objects/12D".parse().unwrap()).unwrap();
        assert_eq!(local_copies.len(), 1);
        assert!(index.copies(&"STR#/FFFFFFFF/12D".parse().unwrap()).unwrap().is_empty());

        // The OBJD stand-ins have no fields; a BHAV that changes between packs does.
        let diffed = index.diff_history().unwrap();
        assert_eq!((diffed.pairs, diffed.changes), (1, 0));
        let old = copies.iter().find(|c| c.pack == "EP1").unwrap().hash.unwrap();
        let new = copies[0].hash.unwrap();
        assert_eq!(index.changed_fields(&old, &new).unwrap(), None);
        assert_eq!(index.diff_history().unwrap().pairs, 0, "compared once");

        let again = index.update(&set).unwrap();
        assert_eq!((again.read, again.unchanged), (0, 3));
        let removed = index.update(&set[1..]).unwrap();
        assert_eq!(removed.removed, 1);
        assert_eq!(index.copies(&key).unwrap().len(), 2);
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Bundles get a local group per file stem like any package: bundles with different names
    /// that share local keys each keep their own copy, and packages with the same name share one.
    #[test]
    fn local_groups_by_file_stem() {
        let dir = std::env::temp_dir().join(format!("plumb-db-local-{}", std::process::id()));
        let objd = ResourceKey::new(TypeId::OBJD, u32::MAX, 0x41A7, 0);
        let bhav = ResourceKey::new(TypeId::BHAV, 0xFFFF_FFFE, 0x1000, 0);
        let shared = ResourceKey::new(TypeId::OBJD, 0x7F00_1234, 0x41A7, 0);
        let files = [
            ("A/Lamp.bundle.package", "lamp"),
            ("B/Chair.bundle.package", "chair"),
            ("A/Fix.package", "fix one"),
            ("B/fix.package", "fix two"),
        ];
        let mut set = Vec::new();
        for (position, (rel, text)) in files.iter().enumerate() {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            package(
                &path,
                &[
                    (objd, text.as_bytes()),
                    (bhav, text.as_bytes()),
                    (shared, text.as_bytes()),
                ],
            );
            set.push(Found {
                path,
                pack: crate::scan::USER_PACK,
                pack_order: 1000,
                rel: format!("Downloads/{rel}"),
                role: Role::Live,
                position: Some(position),
            });
        }
        let mut index = Index::open_writer(&dir.join("user.db")).unwrap();
        index.update(&set).unwrap();

        let copies = |key: &str| index.copies(&key.parse().unwrap()).unwrap();
        assert_eq!(copies("OBJD/local:lamp.bundle/41A7").len(), 1);
        assert_eq!(copies("OBJD/local:chair.bundle/41A7").len(), 1);
        assert_eq!(
            copies("BHAV/local:chair.bundle/1000").len(),
            1,
            "0xFFFFFFFE is local too"
        );
        let fix = copies("OBJD/local:fix/41A7");
        assert_eq!(fix.len(), 2, "same-named packages share a local group");
        assert!(fix[0].path.ends_with("B/fix.package"), "the later one wins");
        assert!(copies("OBJD/FFFFFFFF/41A7").is_empty());
        assert_eq!(copies("OBJD/7F001234/41A7").len(), 4, "real groups are shared");

        // One winner per local group: the two bundles and the pair of fixes.
        let mut winners: Vec<_> = index
            .live_of_type(TypeId::OBJD)
            .unwrap()
            .into_iter()
            .filter(|c| c.instance == 0x41A7)
            .map(|c| {
                index
                    .key_of(TypeId::OBJD, c.scope, c.instance, c.resource)
                    .unwrap()
                    .to_string()
            })
            .collect();
        winners.sort();
        assert_eq!(
            winners,
            [
                "plumb:OBJD/7F001234/41A7",
                "plumb:OBJD/local:chair.bundle/41A7",
                "plumb:OBJD/local:fix/41A7",
                "plumb:OBJD/local:lamp.bundle/41A7",
            ]
        );
        let entries = index.entries(&path_key(&set[0].path), 0, 10).unwrap().unwrap().1;
        assert_eq!(entries[0].key().to_string(), "plumb:OBJD/local:lamp.bundle/41A7");
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An empty folder for one test.
    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plumb-db-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A live user package at `dir/name` holding OBJDs with instances `0..count`.
    fn objects(dir: &Path, name: &str, count: u32, position: usize) -> Found {
        let path = dir.join(name);
        let resources: Vec<(ResourceKey, Vec<u8>)> = (0..count)
            .map(|i| {
                (
                    ResourceKey::new(TypeId::OBJD, 0x7F00_0001, i, 0),
                    format!("{name} {i}").into_bytes(),
                )
            })
            .collect();
        let resources: Vec<(ResourceKey, &[u8])> = resources.iter().map(|(k, d)| (*k, d.as_slice())).collect();
        package(&path, &resources);
        Found {
            path,
            pack: crate::scan::USER_PACK,
            pack_order: 1000,
            rel: format!("Downloads/{name}"),
            role: Role::Live,
            position: Some(position),
        }
    }

    /// A reader sees the index as it was before a refresh or after it, never in between: the
    /// packages, their entries and the live winners always agree.
    #[test]
    fn readers_see_whole_refreshes() {
        let dir = scratch("snapshot");
        let db = dir.join("user.db");
        let old = [objects(&dir, "old.package", 3, 0)];
        let new = [objects(&dir, "new.package", 5, 0)];
        let mut writer = Index::open_writer(&db).unwrap();
        writer.update(&old).unwrap();

        let stop = std::sync::atomic::AtomicBool::new(false);
        let seen = std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                let index = Index::open(&db).unwrap();
                let mut seen = std::collections::HashSet::new();
                while !stop.load(std::sync::atomic::Ordering::Acquire) {
                    let state = index
                        .read(|index| {
                            let count = |table: &str| -> Result<i64> {
                                Ok(index
                                    .conn
                                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
                            };
                            Ok((count("package")?, count("entry")?, count("live_winner")?))
                        })
                        .unwrap();
                    assert!([(1, 3, 3), (1, 5, 5)].contains(&state), "a reader saw {state:?}");
                    seen.insert(state);
                }
                seen
            });
            for round in 0..12 {
                let set = if round % 2 == 0 { &new } else { &old };
                writer
                    .write(|index| {
                        index.update(set)?;
                        index.derive(&[])?;
                        Ok(())
                    })
                    .unwrap();
            }
            stop.store(true, std::sync::atomic::Ordering::Release);
            reader.join().unwrap()
        });
        assert!(!seen.is_empty());
        drop(writer);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Two stems with one local scope would merge their packages' local resources: the update
    /// fails and changes nothing.
    #[test]
    fn local_scope_collisions_fail() {
        let dir = scratch("collision");
        let path = dir.join("Lamp.package");
        package(&path, &[(ResourceKey::new(TypeId::OBJD, u32::MAX, 0x41A7, 0), b"lamp")]);
        let set = [Found {
            path,
            pack: crate::scan::USER_PACK,
            pack_order: 1000,
            rel: "Downloads/Lamp.package".to_owned(),
            role: Role::Live,
            position: Some(0),
        }];
        let mut index = Index::open_writer(&dir.join("user.db")).unwrap();
        index.write(|_| Ok(())).unwrap();
        // Another stem that hashes to lamp's scope.
        index
            .conn
            .execute(
                "INSERT INTO local_group (scope, stem) VALUES (?1, 'chair')",
                [local_scope("lamp")],
            )
            .unwrap();
        let e = index.update(&set).unwrap_err().to_string();
        assert!(e.contains("chair and lamp have the same scope"), "{e}");
        let packages: i64 = index
            .conn
            .query_row("SELECT count(*) FROM package", [], |r| r.get(0))
            .unwrap();
        assert_eq!(packages, 0, "rolled back");
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Readers get a typed error for an index of another version, and a writer leaves it in place
    /// until the rebuild beside it commits.
    #[test]
    fn other_versions_need_a_rebuild() {
        let dir = scratch("version");
        let db = dir.join("game.db");
        let needs = |e: anyhow::Error| e.downcast::<IndexNeedsRebuild>().unwrap().found;
        assert_eq!(needs(Index::open(&db).err().unwrap()), None, "missing");

        let set = [objects(&dir, "a.package", 2, 0)];
        let mut writer = Index::open_writer(&db).unwrap();
        writer.update(&set).unwrap();
        writer
            .conn
            .execute("UPDATE meta SET value = '6' WHERE key = 'schema'", [])
            .unwrap();
        drop(writer);
        assert_eq!(needs(Index::open(&db).err().unwrap()), Some(6));
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        assert_eq!(needs(user.attach_game(&db).unwrap_err()), Some(6));
        drop(user);

        // The rebuild happens beside the old index, which readers keep seeing until it commits.
        let mut writer = Index::open_writer(&db).unwrap();
        assert!(new_path(&db).is_file());
        assert_eq!(needs(Index::open(&db).err().unwrap()), Some(6));
        writer.update(&set).unwrap();
        assert!(!new_path(&db).exists());
        let synchronous: i64 = writer.conn.query_row("PRAGMA synchronous", [], |r| r.get(0)).unwrap();
        assert_eq!(synchronous, 1, "NORMAL after the build");
        let reader = Index::open(&db).unwrap();
        assert_eq!(reader.totals().unwrap().entries, 2);
        drop((writer, reader));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An entry whose contents can't be read never wins, though it loads last.
    #[test]
    fn unreadable_entries_never_win() {
        let dir = scratch("unreadable");
        let key = ResourceKey::new(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0);
        let good = vec![b'g'; 200];
        let (first, last) = (dir.join("first.package"), dir.join("last.package"));
        package(&first, &[(key, &good)]);
        package(&last, &[(key, &[b'b'; 200])]);
        // Make the last copy's RefPack header promise more than its stream holds, within the
        // package's budget.
        let mut data = std::fs::read(&last).unwrap();
        let parsed = Package::parse(data.clone()).unwrap();
        let entry = parsed.entries.iter().find(|e| e.key == key).unwrap();
        assert!(parsed.read(entry).is_ok());
        let size = entry.offset as usize + 6;
        data[size..size + 3].copy_from_slice(&[0x00, 0x04, 0x00]);
        std::fs::write(&last, &data).unwrap();
        let patched = Package::parse(data).unwrap();
        assert!(patched.read(entry).is_err());
        patched.check_budget().unwrap();

        let set: Vec<Found> = [first.clone(), last]
            .into_iter()
            .enumerate()
            .map(|(position, path)| Found {
                rel: format!("Downloads/{}", path.file_name().unwrap().to_string_lossy()),
                path,
                pack: crate::scan::USER_PACK,
                pack_order: 1000,
                role: Role::Live,
                position: Some(position),
            })
            .collect();
        let mut index = Index::open_writer(&dir.join("user.db")).unwrap();
        let updated = index.update(&set).unwrap();
        assert_eq!(updated.errors.len(), 1, "{:?}", updated.errors);

        let winner = index.winner(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0).unwrap().unwrap();
        assert_eq!(winner.path, path_key(&first));
        // The copy that loads last can't be read, so the winner comes first among the copies.
        let copies = index.copies(&"OBJD/7F000001/41A7".parse().unwrap()).unwrap();
        assert_eq!(copies.len(), 2);
        assert_eq!(
            (copies[0].path.as_str(), copies[0].hash),
            (winner.path.as_str(), Some(winner.hash))
        );
        assert!(copies[1].hash.is_none());
        let live = index.live_of_type(TypeId::OBJD).unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].path, path_key(&first));
        use plumb_source::Resources as _;
        let view = index.type_view(TypeId::OBJD).unwrap();
        assert_eq!(view.get(&key).as_deref(), Some(good.as_slice()));
        let view = index.group_view(&[0x7F00_0001]).unwrap();
        assert_eq!(view.get(&key).as_deref(), Some(good.as_slice()));
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Sets the modification time of the file at `path`.
    fn set_mtime(path: &Path, time: std::time::SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    /// The live user package at `path`.
    fn live(path: PathBuf, position: usize) -> Found {
        Found {
            rel: format!("Downloads/{}", path.file_name().unwrap().to_string_lossy()),
            path,
            pack: crate::scan::USER_PACK,
            pack_order: 1000,
            role: Role::Live,
            position: Some(position),
        }
    }

    /// An edit within the same second, to the same size, is still an edit.
    #[test]
    fn sub_second_edits_are_detected() {
        let dir = scratch("subsecond");
        let path = dir.join("price.package");
        let key = ResourceKey::new(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0);
        let second = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        package(&path, &[(key, b"price 350")]);
        let size = std::fs::metadata(&path).unwrap().len();
        set_mtime(&path, second + Duration::from_millis(100));
        let set = [live(path.clone(), 0)];
        let mut index = Index::open_writer(&dir.join("user.db")).unwrap();
        assert_eq!(index.update(&set).unwrap().read, 1);
        let before = index
            .winner(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0)
            .unwrap()
            .unwrap()
            .hash;

        package(&path, &[(key, b"price 299")]);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size, "the same size");
        set_mtime(&path, second + Duration::from_millis(600));
        let updated = index.update(&set).unwrap();
        assert_eq!((updated.read, updated.unchanged), (1, 0));
        let after = index
            .winner(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0)
            .unwrap()
            .unwrap()
            .hash;
        assert_ne!(before, after);
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A package that couldn't be read is read again by every update, though its file looks
    /// the same.
    #[test]
    fn failed_packages_are_retried() {
        let dir = scratch("retry");
        let path = dir.join("late.package");
        let key = ResourceKey::new(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0);
        package(&path, &[(key, b"price 350")]);
        let good = std::fs::read(&path).unwrap();
        let mtime = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::write(&path, vec![0; good.len()]).unwrap();
        set_mtime(&path, mtime);
        let set = [live(path.clone(), 0)];
        let mut index = Index::open_writer(&dir.join("user.db")).unwrap();
        let first = index.update(&set).unwrap();
        assert_eq!((first.read, first.errors.len()), (1, 1));
        let again = index.update(&set).unwrap();
        assert_eq!((again.read, again.unchanged, again.errors.len()), (1, 0, 1));

        // The same size and time, now readable.
        std::fs::write(&path, &good).unwrap();
        set_mtime(&path, mtime);
        let fixed = index.update(&set).unwrap();
        assert_eq!((fixed.read, fixed.entries, fixed.errors.len()), (1, 1, 0));
        assert!(index.winner(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0).unwrap().is_some());
        let package = &index.packages().unwrap()[0];
        assert_eq!(package.error, None);
        assert_eq!(package.mtime, 1_700_000_000);
        assert_eq!(index.update(&set).unwrap().unchanged, 1, "then left alone");
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Makes the RefPack header of `key`'s entry in the package at `path` promise 16 MB, the
    /// file's size unchanged: far past the budget of a file this small.
    fn inflate(path: &Path, key: ResourceKey) {
        let mut data = std::fs::read(path).unwrap();
        let parsed = Package::parse(data.clone()).unwrap();
        parsed.check_budget().unwrap();
        let entry = parsed.entries.iter().find(|e| e.key == key).unwrap();
        let at = entry.offset as usize + 6;
        data[at..at + 3].copy_from_slice(&[0xFF; 3]);
        std::fs::write(path, &data).unwrap();
        assert!(Package::parse(data).unwrap().check_budget().is_err());
    }

    /// Nothing reads resources from a package whose entries expand past its budget, though the
    /// index still lists them from before: derivation skips it, and contents and views can't be
    /// read from it.
    #[test]
    fn over_budget_packages_are_never_decompressed() {
        let dir = scratch("budget");
        let path = dir.join("bomb.package");
        let tree = ResourceKey::new(TypeId::BHAV, 0x7F00_0001, 0x1000, 0);
        let filler = ResourceKey::new(TypeId::STR, 0x7F00_0001, 0x12D, 0);
        let src = "bhav 0x1000 \"Tick\" {\n    temp[0] = 1 -> true\n}";
        let bhav = simantics_asm::assemble(src).unwrap().remove(0).bhav.to_bytes();
        package(&path, &[(tree, &bhav), (filler, &[b'x'; 64])]);
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index.update(&[live(path.clone(), 0)]).unwrap();
        let winner = index
            .winner_of(&"BHAV/7F000001/1000".parse().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(index.contents(&winner).unwrap(), bhav);
        index.close_packages();

        inflate(&path, filler);
        let derived = index.derive(&[]).unwrap();
        assert_eq!(derived.contents, 0);
        assert_eq!(index.name_of(&"BHAV/7F000001/1000".parse().unwrap()).unwrap(), None);
        let e = index.contents(&winner).unwrap_err();
        assert!(format!("{e:#}").contains("budget"), "{e:#}");
        use plumb_source::Resources as _;
        assert_eq!(index.type_view(TypeId::BHAV).unwrap().get(&tree), None);
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A user index tells a reader whether it was written over the game index as it is now.
    #[test]
    fn user_index_knows_the_game_index_beneath_it() {
        let dir = scratch("pair");
        let (game_db, user_db) = (dir.join("game.db"), dir.join("user.db"));
        let mut game = Index::open_writer(&game_db).unwrap();
        game.update(&[objects(&dir, "base.package", 2, 0)]).unwrap();
        let mut user = Index::open_writer(&user_db).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[objects(&dir, "mod.package", 1, 0)]).unwrap();
        let reader = crate::IndexPaths {
            game: game_db.clone(),
            user: Some(user_db.clone()),
        }
        .open()
        .unwrap();
        assert!(reader.read(|r| r.matches_game()).unwrap());

        // The game refresh commits first.
        let more = [objects(&dir, "base.package", 2, 0), objects(&dir, "ep1.package", 1, 1)];
        game.update(&more).unwrap();
        assert!(!reader.read(|r| r.matches_game()).unwrap());
        user.update(&[objects(&dir, "mod.package", 1, 0)]).unwrap();
        assert!(reader.read(|r| r.matches_game()).unwrap());
        // A game write that leaves its effective view as it was changes nothing.
        game.write(|_| Ok(())).unwrap();
        assert!(reader.read(|r| r.matches_game()).unwrap());
        drop((game, user, reader));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
