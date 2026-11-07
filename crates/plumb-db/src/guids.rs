//! The object GUIDs in use, for choosing a new object's GUIDs without reading every package.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;
use plumb_core::TypeId;
use plumb_source::workshop::TakenGuids;

use crate::index::{Index, path_key, stamp};
use crate::query::Layer;

impl Index {
    /// The GUIDs in use: every GUID an OBJD of the game defines, older packs' copies included,
    /// and those of user content's live OBJDs, with the filename of the object defining each.
    pub fn taken_guids(&self) -> Result<TakenGuids> {
        self.read(|index| {
            let mut taken = TakenGuids::default();
            for &(schema, layer) in index.schemas() {
                if layer == Layer::Game {
                    // The game's whole table is one index scan, where joining it to the live
                    // entries costs a random read of a large file per OBJD.
                    let mut stmt = index
                        .conn
                        .prepare(&format!("SELECT DISTINCT guid FROM {schema}.guid"))?;
                    for guid in stmt.query_map([], |r| r.get::<_, u32>(0))? {
                        taken.insert_game(guid?);
                    }
                    continue;
                }
                let mut stmt = index.conn.prepare(&format!(
                    "SELECT DISTINCT g.guid, n.name FROM {schema}.guid g
                     JOIN {schema}.entry e ON e.hash = g.hash
                     JOIN {schema}.package p ON p.id = e.package
                     LEFT JOIN {schema}.name n ON n.hash = g.hash AND n.kind = 'object'
                     WHERE e.type = ?1 AND p.role = 'live'"
                ))?;
                let rows = stmt.query_map([TypeId::OBJD.0], |r| {
                    Ok((r.get::<_, u32>(0)?, r.get::<_, Option<String>>(1)?))
                })?;
                for row in rows {
                    let (guid, name) = row?;
                    taken.insert_user(guid, name.as_deref().unwrap_or_default());
                }
            }
            Ok(taken)
        })
    }

    /// Of the package files `paths`, those this index doesn't hold as they are on disk now: new
    /// or changed since the last update, or unreadable then.
    pub fn unindexed(&self, paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
        self.read(|index| {
            let mut stmt = index
                .conn
                .prepare("SELECT path, size, mtime_ns FROM main.package WHERE error IS NULL")?;
            let known: HashMap<String, (u64, i64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(paths
                .iter()
                .filter(|p| stamp(p).is_none_or(|now| known.get(&path_key(p)) != Some(&now)))
                .cloned()
                .collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use plumb_core::ResourceKey;
    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
    use plumb_resources::{Objd, objd};

    use std::path::Path;

    use super::*;
    use crate::scan::{Found, Role};

    fn objd(name: &str, guid: u32) -> Vec<u8> {
        let mut fields = [0; objd::FIELD_COUNT];
        fields[objd::field::GUID] = guid as u16;
        fields[objd::field::GUID + 1] = (guid >> 16) as u16;
        let mut filename = [0; plumb_resources::bin::FILENAME_LEN];
        filename[..name.len()].copy_from_slice(name.as_bytes());
        Objd {
            filename,
            fields,
            name: None,
            trailing: Vec::new(),
        }
        .to_bytes()
    }

    fn package(path: &Path, objds: &[(u32, &str, u32)]) {
        let mut writer = PackageWriter::new(IndexFormat::Long);
        for &(instance, name, guid) in objds {
            let key = ResourceKey::new(TypeId::OBJD, 0x7F00_0001, instance, 0);
            writer.add(key, &objd(name, guid), Compression::None).unwrap();
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, writer.write().unwrap()).unwrap();
    }

    fn live(path: &Path, pack: &'static str) -> Found {
        Found {
            path: path.to_owned(),
            pack,
            pack_order: 0,
            rel: String::new(),
            role: Role::Live,
            position: Some(0),
        }
    }

    #[test]
    fn guids_come_from_both_layers() {
        let dir = std::env::temp_dir().join(format!("plumb-db-guids-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game/objects.package");
        let downloads = dir.join("user/Downloads/desk.package");
        package(&game, &[(0x41A7, "Lamp", 0x1111_0001)]);
        package(
            &downloads,
            &[(0x4200, "Desk", 0x2222_0001), (0x4201, "Desk copy", 0x2222_0002)],
        );
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index.update(&[live(&game, "Base")]).unwrap();
        index.derive(&[]).unwrap();
        drop(index);
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.update(&[live(&downloads, "User")]).unwrap();
        user.derive(&[]).unwrap();
        user.attach_game(&dir.join("game.db")).unwrap();

        let taken = user.taken_guids().unwrap();
        assert_eq!(taken.len(), 3);
        assert!(!taken.is_free(0x1111_0001, "Lamp"), "the game's");
        assert!(taken.is_free(0x2222_0001, "desk"), "an earlier build of the desk");
        assert!(!taken.is_free(0x2222_0001, "Chair"));
        assert!(taken.is_free(0x3333_0001, "Chair"));

        // A package added or changed since the update isn't in the index.
        let added = dir.join("user/Downloads/chair.package");
        package(&added, &[(0x4300, "Chair", 0x3333_0001)]);
        assert_eq!(user.unindexed(&[downloads.clone(), added.clone()]).unwrap(), [added]);
        package(&downloads, &[(0x4200, "Desk", 0x2222_0001)]);
        assert_eq!(user.unindexed(std::slice::from_ref(&downloads)).unwrap(), [downloads]);
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
