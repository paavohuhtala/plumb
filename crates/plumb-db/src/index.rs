//! Building and updating an index: one SQLite database holding every package of a set, its
//! entries and the hash of every entry's decompressed contents.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Instant, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use plumb_core::{Package, TypeId};
use rayon::prelude::*;
use rusqlite::{Connection, OptionalExtension, params};

use crate::scan::Found;

/// Bump when the schema or what is stored changes; an index of another version is rebuilt.
const SCHEMA_VERSION: i64 = 6;

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- Every package of the set. position: the place in registration order among live packages,
-- the last registered winning. mtime: seconds since the Unix epoch. created: the DBPF header's
-- created-date field, NULL if the header can't be read. file_hash: the whole file's xxh3-128.
-- provenance, confidence, evidence (signal names, space-separated): where a game package comes
-- from (provenance.rs); NULL for user content.
CREATE TABLE package (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    pack TEXT NOT NULL,
    pack_order INTEGER NOT NULL,
    rel TEXT NOT NULL,
    role TEXT NOT NULL,
    position INTEGER,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    created INTEGER,
    file_hash BLOB,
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
-- its local_group.scope, the same in every index. hash: NULL if the contents can't be read.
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
    hash BLOB,
    PRIMARY KEY (package, idx)
) WITHOUT ROWID;
CREATE INDEX entry_key ON entry (type, scope, instance, resource);
CREATE INDEX entry_hash ON entry (hash);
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

/// Indexes added since the schema's version: created on open where missing.
const LATER_INDEXES: &str = "CREATE INDEX IF NOT EXISTS entry_scope ON entry (scope);
DROP INDEX IF EXISTS entry_hash_scope;";

pub struct Index {
    pub(crate) conn: Connection,
    /// Whether a game index is attached as schema `game`, the layer beneath this one.
    pub(crate) game: bool,
    /// Packages opened by [`Index::contents`], kept until [`Index::close_packages`].
    pub(crate) open: crate::xref::OpenPackages,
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
    size: u64,
    mtime: i64,
    file: ReadFile,
}

/// A package file as read: its hash, its header's created date and its entries.
struct ReadFile {
    hash: Option<[u8; 16]>,
    created: Option<u32>,
    rows: Result<Vec<Row>, String>,
}

impl Index {
    /// Opens the index at `path`, creating it, or recreating it if it has another schema.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: Option<String> = conn
            .query_row("SELECT value FROM meta WHERE key = 'schema'", [], |r| r.get(0))
            .optional()
            .unwrap_or(None);
        if version.and_then(|v| v.parse().ok()) != Some(SCHEMA_VERSION) {
            drop(conn);
            for suffix in ["", "-wal", "-shm"] {
                let file = PathBuf::from(format!("{}{suffix}", path.display()));
                if file.exists() {
                    std::fs::remove_file(&file)?;
                }
            }
            let conn = Connection::open(path)?;
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "foreign_keys", true)?;
            conn.execute_batch(SCHEMA)?;
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('schema', ?1)",
                [SCHEMA_VERSION.to_string()],
            )?;
            conn.execute_batch(LATER_INDEXES)?;
            crate::derive::ensure_schema(&conn)?;
            crate::live::ensure(&conn, "main")?;
            return Ok(Self {
                conn,
                game: false,
                open: Default::default(),
            });
        }
        conn.execute_batch(LATER_INDEXES)?;
        crate::derive::ensure_schema(&conn)?;
        crate::live::ensure(&conn, "main")?;
        Ok(Self {
            conn,
            game: false,
            open: Default::default(),
        })
    }

    /// Attaches the game index at `path` beneath this one, a user-content index: copies and
    /// contents are then looked up in both, and [`diff_overrides`](Self::diff_overrides) compares
    /// this index's overrides with the game's copies.
    pub fn attach_game(&mut self, path: &Path) -> Result<()> {
        let path = path.to_string_lossy();
        self.conn.execute("ATTACH DATABASE ?1 AS game", [path.as_ref()])?;
        self.conn
            .execute_batch(&LATER_INDEXES.replace("EXISTS entry_", "EXISTS game.entry_"))?;
        crate::live::ensure(&self.conn, "game")?;
        self.game = true;
        Ok(())
    }

    /// Makes the index hold exactly `found`: reads new and changed packages (by size and
    /// modification time), drops removed ones, refreshes every package's role and position, and
    /// judges where each game package comes from.
    pub fn update(&mut self, found: &[Found]) -> Result<Updated> {
        let start = Instant::now();
        let mut out = Updated::default();
        let known: HashMap<String, (i64, u64, i64)> = {
            let mut stmt = self.conn.prepare("SELECT path, id, size, mtime FROM package")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let stamp = |path: &Path| -> Option<(u64, i64)> {
            let meta = std::fs::metadata(path).ok()?;
            let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            Some((meta.len(), mtime))
        };

        // A crash mid-update loses at most the update: the index is rebuilt from the packages.
        self.conn.pragma_update(None, "synchronous", "OFF")?;
        let tx = self.conn.transaction()?;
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
                (Some(&(id, size, mtime)), Some(now)) if (size, mtime) == now => {
                    tx.execute(
                        "UPDATE package SET pack = ?2, pack_order = ?3, rel = ?4, role = ?5, position = ?6 WHERE id = ?1",
                        params![id, f.pack, f.pack_order, f.rel, f.role.as_str(), f.position],
                    )?;
                    out.unchanged += 1;
                }
                (Some(&(id, _, _)), _) => {
                    tx.execute("DELETE FROM package WHERE id = ?1", [id])?;
                    to_read.push(i);
                }
                (None, _) => to_read.push(i),
            }
        }

        // Packages are read in parallel and written here, one at a time.
        let (send, receive) = mpsc::sync_channel::<ReadPackage>(32);
        std::thread::scope(|scope| -> Result<()> {
            scope.spawn(|| {
                to_read.par_iter().for_each_with(send, |send, &i| {
                    let f = &found[i];
                    let (size, mtime) = stamp(&f.path).unwrap_or_default();
                    let _ = send.send(ReadPackage {
                        found: i,
                        size,
                        mtime,
                        file: read_package(&f.path),
                    });
                });
            });
            let mut add_package = tx.prepare(
                "INSERT INTO package (path, pack, pack_order, rel, role, position, size, mtime, created, file_hash, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let mut add_entry = tx.prepare(
                "INSERT INTO entry (package, idx, type, grp, instance, resource, scope, offset, stored, hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            let mut add_content = tx.prepare("INSERT OR IGNORE INTO content (hash, type, size) VALUES (?1, ?2, ?3)")?;
            let mut add_local = tx.prepare("INSERT OR IGNORE INTO local_group (scope, stem) VALUES (?1, ?2)")?;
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
                    read.size,
                    read.mtime,
                    read.file.created,
                    read.file.hash,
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
                if rows.iter().any(|row| is_local(row.group)) {
                    add_local.execute(params![local, stem])?;
                }
                for row in rows {
                    let scope = if is_local(row.group) {
                        local
                    } else {
                        i64::from(row.group)
                    };
                    let hash = row
                        .content
                        .map(|(hash, size)| add_content.execute(params![hash, row.type_id, size]).map(|_| hash));
                    let hash = hash.transpose()?;
                    if hash.is_none() {
                        out.errors
                            .push(format!("{}: entry {} can't be read", f.path.display(), row.idx));
                    }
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
                        hash
                    ])?;
                    out.entries += 1;
                }
            }
            Ok(())
        })?;
        tx.commit()?;
        self.classify_provenance()?;
        out.seconds = start.elapsed().as_secs_f64();
        Ok(out)
    }
}

/// A package file's hash and header, and its entries, every one decompressed and hashed. The
/// compression directory is left out: it describes the package, not a resource. A package whose
/// entries expand past its budget is an error, so none of it is decompressed.
fn read_package(path: &Path) -> ReadFile {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) => {
            return ReadFile {
                hash: None,
                created: None,
                rows: Err(e.to_string()),
            };
        }
    };
    let hash = Some(xxhash_rust::xxh3::xxh3_128(&data).to_le_bytes());
    match Package::parse(data) {
        Ok(package) => ReadFile {
            hash,
            created: Some(package.header.created),
            rows: package
                .check_budget()
                .map(|()| entry_rows(&package))
                .map_err(|e| e.to_string()),
        },
        Err(e) => ReadFile {
            hash,
            created: None,
            rows: Err(e.to_string()),
        },
    }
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

/// The scope of the local group of packages with file stem `stem`: 2^32 plus a hash of the stem,
/// so it is the same in every index.
pub fn local_scope(stem: &str) -> i64 {
    (1 << 32) + i64::from(xxhash_rust::xxh3::xxh3_64(stem.as_bytes()) as u32)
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

fn path_key(path: &Path) -> String {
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
        let mut index = Index::open(&dir.join("game.db")).unwrap();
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
        let mut index = Index::open(&dir.join("user.db")).unwrap();
        index.update(&set).unwrap();
        crate::live::ensure(&index.conn, "main").unwrap();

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
}
