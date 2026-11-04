//! Stored field diffs: which fields changed between consecutive packs' copies of every resource
//! with a pack history. Only the paths are stored; values are read from the contents when shown.

use std::collections::HashMap;
use std::time::Instant;

use anyhow::{Result, anyhow};
use plumb_core::{Package, TypeId};
use plumb_source::{FieldChange, diff_fields, fields};
use rayon::prelude::*;
use rusqlite::{OptionalExtension, params};

use crate::index::Index;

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
        let start = Instant::now();
        let mut out = Diffed::default();
        let rels: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT rel FROM package WHERE role = 'history' ORDER BY rel")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let tx = self.conn.transaction()?;
        let mut field_ids: HashMap<String, i64> = {
            let mut stmt = tx.prepare("SELECT path, id FROM field")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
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
                let (old, new) = (Package::open(old_path)?, Package::open(new_path)?);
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
                let mut add_pair = tx.prepare("INSERT INTO diffed (old, new, changes) VALUES (?1, ?2, ?3)")?;
                let mut add_field = tx.prepare("INSERT INTO field (path) VALUES (?1)")?;
                let mut add_change = tx.prepare("INSERT OR IGNORE INTO field_change (pair, field) VALUES (?1, ?2)")?;
                for (p, changes) in diffs {
                    add_pair.execute(params![p.old, p.new, changes.as_ref().map(Vec::len)])?;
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
            }
        }
        tx.commit()?;
        out.seconds = start.elapsed().as_secs_f64();
        Ok(out)
    }

    /// The stored paths of the fields that differ from content `old` to `new`; `None` if the
    /// pair wasn't compared or has no fields.
    pub fn changed_fields(&self, old: &[u8; 16], new: &[u8; 16]) -> Result<Option<Vec<String>>> {
        let pair: Option<(i64, Option<i64>)> = self
            .conn
            .query_row(
                "SELECT id, changes FROM diffed WHERE old = ?1 AND new = ?2",
                params![old, new],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((pair, Some(_))) = pair else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare(
            "SELECT f.path FROM field_change c JOIN field f ON f.id = c.field WHERE c.pair = ?1 ORDER BY f.id",
        )?;
        let rows = stmt.query_map([pair], |r| r.get(0))?;
        Ok(Some(rows.collect::<rusqlite::Result<_>>()?))
    }

    /// The decompressed contents with hash `hash`, read from a package that holds them.
    pub fn read_content(&self, hash: &[u8; 16]) -> Result<Vec<u8>> {
        let (path, idx): (String, usize) = self
            .conn
            .query_row(
                "SELECT p.path, e.idx FROM entry e JOIN package p ON p.id = e.package WHERE e.hash = ?1 LIMIT 1",
                [hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| anyhow!("no package holds these contents"))?;
        let package = Package::open(&path)?;
        Ok(package.read(&package.entries[idx])?.into_owned())
    }

    /// The field differences between two contents of `type_id`, with their values; `None` if
    /// either has no fields.
    pub fn diff_contents(&self, type_id: TypeId, old: &[u8; 16], new: &[u8; 16]) -> Result<Option<Vec<FieldChange>>> {
        let old = fields(type_id, &self.read_content(old)?);
        let new = fields(type_id, &self.read_content(new)?);
        Ok(old.zip(new).map(|(a, b)| diff_fields(&a, &b)))
    }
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
        let mut index = Index::open(&dir.join("game.db")).unwrap();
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
}
