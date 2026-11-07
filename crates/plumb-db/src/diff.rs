//! Stored field diffs: which fields changed between consecutive packs' copies of every resource
//! with a pack history. Only the paths are stored; values are read from the contents when shown.

use std::collections::HashMap;
use std::time::Instant;

use anyhow::{Result, anyhow};
use plumb_core::{Package, TypeId};
use plumb_source::{FieldChange, diff_fields, fields};
use rayon::prelude::*;
use rusqlite::{OptionalExtension, params};

use crate::index::{Index, open_package};

/// What [`Index::diff_history`] did.
#[derive(Debug, Default)]
pub struct Diffed {
    /// Pairs of contents compared.
    pub pairs: usize,
    /// Fields found changed in them.
    pub changes: usize,
    pub seconds: f64,
}

struct Pair {
    type_id: u32,
    old: [u8; 16],
    new: [u8; 16],
    old_idx: usize,
    new_idx: usize,
}

impl Index {
    /// Compares the fields of every resource that changed between two consecutive packs' copies
    /// of a file with a pack history, skipping pairs compared before.
    pub fn diff_history(&mut self) -> Result<Diffed> {
        self.write(Self::diff_pack_history)
    }

    fn diff_pack_history(&mut self) -> Result<Diffed> {
        let start = Instant::now();
        let mut out = Diffed::default();
        let rels: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT rel FROM package WHERE role = 'history' ORDER BY rel")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let tx = &self.conn;
        let mut field_ids = field_ids(tx)?;
        for rel in rels {
            let copies: Vec<(i64, String)> = {
                let mut stmt =
                    tx.prepare("SELECT id, path FROM package WHERE rel = ?1 AND error IS NULL ORDER BY pack_order")?;
                let rows = stmt.query_map([&rel], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for pair in copies.windows(2) {
                let [(old_package, old_path), (new_package, new_path)] = pair else {
                    continue;
                };
                let pairs: Vec<Pair> = {
                    let mut stmt = tx.prepare(
                        "SELECT a.type, a.hash, b.hash, MIN(a.idx), MIN(b.idx)
                         FROM entry a JOIN entry b
                           ON b.type = a.type AND b.scope = a.scope AND b.instance = a.instance AND b.resource = a.resource
                         WHERE a.package = ?1 AND b.package = ?2 AND a.hash != b.hash
                           AND NOT EXISTS (SELECT 1 FROM diffed d WHERE d.old = a.hash AND d.new = b.hash)
                         GROUP BY a.hash, b.hash",
                    )?;
                    let rows = stmt.query_map([old_package, new_package], |r| {
                        Ok(Pair {
                            type_id: r.get(0)?,
                            old: r.get(1)?,
                            new: r.get(2)?,
                            old_idx: r.get(3)?,
                            new_idx: r.get(4)?,
                        })
                    })?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                        .into_iter()
                        .filter(|p| plumb_source::has_fields(TypeId(p.type_id)))
                        .collect()
                };
                if pairs.is_empty() {
                    continue;
                }
                // A package that can't be read now is compared by a later update.
                let (Ok(old), Ok(new)) = (open_package(old_path, false), open_package(new_path, false)) else {
                    continue;
                };
                let diffs: Vec<(&Pair, Option<Vec<FieldChange>>)> = pairs
                    .par_iter()
                    .map(|p| {
                        let read = |package: &Package, idx: usize| {
                            let data = package.read(&package.entries[idx]).ok()?;
                            fields(TypeId(p.type_id), &data)
                        };
                        let changes = read(&old, p.old_idx)
                            .zip(read(&new, p.new_idx))
                            .map(|(a, b)| diff_fields(&a, &b));
                        (p, changes)
                    })
                    .collect();
                let diffs = diffs.into_iter().map(|(p, changes)| (p.old, p.new, changes));
                store(tx, &mut field_ids, diffs, &mut out)?;
            }
        }
        out.seconds = start.elapsed().as_secs_f64();
        Ok(out)
    }

    /// Compares the fields of every live resource in this user-content index that overrides a
    /// different copy in the attached game index with the game's winning copy, skipping pairs
    /// compared before.
    pub fn diff_overrides(&mut self) -> Result<Diffed> {
        if !self.game {
            return Err(anyhow!("no game index attached"));
        }
        self.write(Self::diff_game_overrides)
    }

    fn diff_game_overrides(&mut self) -> Result<Diffed> {
        let start = Instant::now();
        let mut out = Diffed::default();
        let tx = &self.conn;
        let mut field_ids = field_ids(tx)?;
        // (type, game copy, user copy, game package, game idx, user package, user idx)
        type Row = (u32, [u8; 16], [u8; 16], String, usize, String, usize);
        let rows: Vec<Row> = {
            let mut stmt = tx.prepare(
                "SELECT u.type, w.hash, u.hash, gp.path, w.idx, up.path, MIN(u.idx)
                 FROM main.entry u JOIN main.package up ON up.id = u.package
                 JOIN game.live_winner w ON w.type = u.type AND w.scope = u.scope AND w.instance = u.instance
                                        AND w.resource = u.resource
                 JOIN game.package gp ON gp.id = w.package
                 WHERE up.role = 'live' AND u.hash != w.hash
                   AND NOT EXISTS (SELECT 1 FROM main.diffed d WHERE d.old = w.hash AND d.new = u.hash)
                 GROUP BY w.hash, u.hash
                 ORDER BY up.path",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<Row>>>()?
                .into_iter()
                .filter(|r| plumb_source::has_fields(TypeId(r.0)))
                .collect()
        };
        // Packages that can't be read now are compared by a later update.
        let mut game: HashMap<String, Option<Package>> = HashMap::new();
        for user_rows in rows.chunk_by(|a, b| a.5 == b.5) {
            let Ok(user) = open_package(&user_rows[0].5, false) else {
                continue;
            };
            for r in user_rows {
                if !game.contains_key(&r.3) {
                    game.insert(r.3.clone(), open_package(&r.3, false).ok());
                }
            }
            let diffs: Vec<_> = user_rows
                .par_iter()
                .filter_map(|(type_id, old, new, game_path, game_idx, _, user_idx)| {
                    let game = game[game_path].as_ref()?;
                    let read = |package: &Package, idx: usize| {
                        let data = package.read(&package.entries[idx]).ok()?;
                        fields(TypeId(*type_id), &data)
                    };
                    let changes = read(game, *game_idx)
                        .zip(read(&user, *user_idx))
                        .map(|(a, b)| diff_fields(&a, &b));
                    Some((*old, *new, changes))
                })
                .collect();
            store(tx, &mut field_ids, diffs.into_iter(), &mut out)?;
        }
        out.seconds = start.elapsed().as_secs_f64();
        Ok(out)
    }

    /// The stored paths of the fields that differ from content `old` to `new`; `None` if the
    /// pair wasn't compared or has no fields.
    pub fn changed_fields(&self, old: &[u8; 16], new: &[u8; 16]) -> Result<Option<Vec<String>>> {
        let pair: Option<(i64, Option<i64>)> = self
            .conn
            .prepare_cached("SELECT id, changes FROM diffed WHERE old = ?1 AND new = ?2")?
            .query_row(params![old, new], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((pair, Some(_))) = pair else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare_cached(
            "SELECT f.path FROM field_change c JOIN field f ON f.id = c.field WHERE c.pair = ?1 ORDER BY f.id",
        )?;
        let rows = stmt.query_map([pair], |r| r.get(0))?;
        Ok(Some(rows.collect::<rusqlite::Result<_>>()?))
    }

    /// The decompressed contents with hash `hash`, read from a package in this index or the
    /// attached game index that holds them. The package stays open like one
    /// [`contents`](Self::contents) reads.
    pub fn read_content(&self, hash: &[u8; 16]) -> Result<Vec<u8>> {
        let schemas: &[&str] = if self.game { &["main", "game"] } else { &["main"] };
        for schema in schemas {
            let found: Option<(String, usize)> = self
                .conn
                .prepare_cached(&format!(
                    "SELECT p.path, e.idx FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                     WHERE e.hash = ?1 LIMIT 1"
                ))?
                .query_row([hash], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            if let Some((path, idx)) = found {
                let package = self.package(&path)?;
                let entry = package
                    .entries
                    .get(idx)
                    .ok_or_else(|| anyhow!("{path} has no entry {idx}"))?;
                return Ok(package.read(entry)?.into_owned());
            }
        }
        Err(anyhow!("no package holds these contents"))
    }

    /// The field differences between two contents of `type_id`, with their values; `None` if
    /// either has no fields.
    pub fn diff_contents(&self, type_id: TypeId, old: &[u8; 16], new: &[u8; 16]) -> Result<Option<Vec<FieldChange>>> {
        let old = fields(type_id, &self.read_content(old)?);
        let new = fields(type_id, &self.read_content(new)?);
        Ok(old.zip(new).map(|(a, b)| diff_fields(&a, &b)))
    }
}

/// Field path → id, for interning paths.
fn field_ids(tx: &rusqlite::Connection) -> Result<HashMap<String, i64>> {
    let mut stmt = tx.prepare("SELECT path, id FROM field")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Records compared pairs of contents and the paths of their changed fields.
fn store(
    tx: &rusqlite::Connection,
    field_ids: &mut HashMap<String, i64>,
    diffs: impl Iterator<Item = ([u8; 16], [u8; 16], Option<Vec<FieldChange>>)>,
    out: &mut Diffed,
) -> Result<()> {
    let mut add_pair = tx.prepare("INSERT OR IGNORE INTO diffed (old, new, changes) VALUES (?1, ?2, ?3)")?;
    let mut add_field = tx.prepare("INSERT INTO field (path) VALUES (?1)")?;
    let mut add_change = tx.prepare("INSERT OR IGNORE INTO field_change (pair, field) VALUES (?1, ?2)")?;
    for (old, new, changes) in diffs {
        if add_pair.execute(params![old, new, changes.as_ref().map(Vec::len)])? == 0 {
            continue;
        }
        let pair = tx.last_insert_rowid();
        out.pairs += 1;
        for c in changes.into_iter().flatten() {
            let field = match field_ids.get(&c.path) {
                Some(&id) => id,
                None => {
                    add_field.execute([&c.path])?;
                    let id = tx.last_insert_rowid();
                    field_ids.insert(c.path, id);
                    id
                }
            };
            add_change.execute(params![pair, field])?;
            out.changes += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use plumb_core::ResourceKey;
    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};

    use crate::Index;
    use crate::scan::{Found, Role};

    #[test]
    fn stores_changed_fields_of_history() {
        let dir = std::env::temp_dir().join(format!("plumb-db-diff-{}", std::process::id()));
        let key = ResourceKey::new(plumb_core::TypeId::BHAV, 0x7FD4_6CD0, 0x109, 0);
        let mut set = Vec::new();
        for (order, (pack, locals)) in [("Base", 1), ("EP1", 2)].into_iter().enumerate() {
            let src = format!("bhav 0x109 \"T\" {{\n    locals {locals}\n    local[0] = 1 -> true else false\n}}");
            let bhav = simantics_asm::assemble(&src).unwrap()[0].bhav.to_bytes();
            let path = dir.join(pack).join("objects.package");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut writer = PackageWriter::new(IndexFormat::Long);
            writer.add(key, &bhav, Compression::RefPack).unwrap();
            std::fs::write(&path, writer.write().unwrap()).unwrap();
            set.push(Found {
                path,
                pack,
                pack_order: order,
                rel: "Res/Objects/objects.package".into(),
                role: if order == 0 { Role::History } else { Role::Live },
                position: (order == 1).then_some(0),
            });
        }
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index.update(&set).unwrap();
        let diffed = index.diff_history().unwrap();
        assert_eq!((diffed.pairs, diffed.changes), (1, 1));
        let copies = index.copies(&"BHAV/7FD46CD0/109".parse().unwrap()).unwrap();
        let (new, old) = (copies[0].hash.unwrap(), copies[1].hash.unwrap());
        assert_eq!(
            index.changed_fields(&old, &new).unwrap(),
            Some(vec!["locals".to_owned()])
        );
        let values = index.diff_contents(key.type_id, &old, &new).unwrap().unwrap();
        assert_eq!(values[0].new, Some(toml::Value::Integer(2)));
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn bhav_package(path: &std::path::Path, locals: u8) {
        let key = ResourceKey::new(plumb_core::TypeId::BHAV, 0x7FD4_6CD0, 0x109, 0);
        let src = format!("bhav 0x109 \"T\" {{\n    locals {locals}\n    local[0] = 1 -> true else false\n}}");
        let bhav = simantics_asm::assemble(&src).unwrap()[0].bhav.to_bytes();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut writer = PackageWriter::new(IndexFormat::Long);
        writer.add(key, &bhav, Compression::RefPack).unwrap();
        std::fs::write(path, writer.write().unwrap()).unwrap();
    }

    #[test]
    fn compares_user_overrides_with_the_game() {
        let dir = std::env::temp_dir().join(format!("plumb-db-user-{}", std::process::id()));
        let game_package = dir.join("game/objects.package");
        bhav_package(&game_package, 1);
        let mut game = Index::open_writer(&dir.join("game.db")).unwrap();
        game.update(&[Found {
            path: game_package,
            pack: "Base",
            pack_order: 0,
            rel: "Res/Objects/objects.package".into(),
            role: Role::Live,
            position: Some(0),
        }])
        .unwrap();
        drop(game);

        let user_dir = dir.join("user");
        bhav_package(&user_dir.join("Downloads/a.package"), 2);
        bhav_package(&user_dir.join("Downloads/b.package"), 1);
        bhav_package(&user_dir.join("Neighborhoods/N001/N001_Neighborhood.package"), 3);
        let found = crate::scan_user(&user_dir);
        let roles: Vec<_> = found.iter().map(|f| (f.rel.as_str(), f.role, f.position)).collect();
        assert_eq!(
            roles,
            [
                ("Downloads/a.package", Role::Live, Some(0)),
                ("Downloads/b.package", Role::Live, Some(1)),
                ("Neighborhoods/N001/N001_Neighborhood.package", Role::Save, None)
            ]
        );
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.update(&found).unwrap();
        user.attach_game(&dir.join("game.db")).unwrap();
        let diffed = user.diff_overrides().unwrap();
        assert_eq!((diffed.pairs, diffed.changes), (1, 1), "a.package against the game");
        let summary = user.override_summary().unwrap();
        assert_eq!(
            (
                summary.overrides,
                summary.identical,
                summary.shared,
                summary.conflicting
            ),
            (2, 1, 1, 1)
        );
        let copies = user.copies(&"BHAV/7FD46CD0/109".parse().unwrap()).unwrap();
        let order: Vec<_> = copies.iter().map(|c| (c.layer, c.rel.as_str())).collect();
        assert_eq!(
            order,
            [
                (crate::Layer::User, "Downloads/b.package"),
                (crate::Layer::User, "Downloads/a.package"),
                (crate::Layer::Game, "Res/Objects/objects.package"),
                (crate::Layer::User, "Neighborhoods/N001/N001_Neighborhood.package"),
            ]
        );
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
