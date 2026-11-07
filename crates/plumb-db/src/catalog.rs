//! Every loaded object for catalog listings: the winning copy of each OBJD key with its fields,
//! names and catalog text, read from the derived tables without opening packages.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use anyhow::Result;
use plumb_core::TypeId;
use plumb_resources::str::DEFAULT_LANGUAGE;

use crate::index::Index;
use crate::query::{KeyQuery, Layer};

/// The OBJD field holding the catalog strings' instance.
const CATALOG_STRINGS_ID: usize = 0x29;

/// A loaded object: the winning copy of an OBJD key.
#[derive(Debug, Clone)]
pub struct ObjectRow {
    pub key: KeyQuery,
    /// The group as entries store it.
    pub scope: i64,
    pub layer: Layer,
    pub pack: String,
    pub path: String,
    /// The package's position in its layer's load order and the entry's index in the package.
    pub position: i64,
    pub idx: i64,
    /// The first pack whose copy of the game's files has the key; `None` for user content
    /// overriding nothing.
    pub origin: Option<String>,
    /// The OBJD's name.
    pub name: Option<String>,
    /// The catalog name and description, in US English.
    pub catalog_name: Option<String>,
    pub description: Option<String>,
    /// The catalog name and description in the other languages that differ from US English.
    pub translations: Vec<(u8, Option<String>, Option<String>)>,
    pub fields: Vec<u16>,
}

impl ObjectRow {
    pub fn field(&self, index: usize) -> u16 {
        self.fields.get(index).copied().unwrap_or(0)
    }
}

impl Index {
    /// The winning live copy of every OBJD key with resource word 0.
    pub fn objects(&self) -> Result<Vec<ObjectRow>> {
        // (scope, instance) → row, the topmost layer's.
        let mut objects: HashMap<(i64, u32), ObjectRow> = HashMap::new();
        // (scope, instance) → the winning copy's strings by language, the topmost layer's.
        type Strings = Vec<(u8, Option<String>, Option<String>)>;
        let mut catalogs: HashMap<(i64, u32), (usize, Strings)> = HashMap::new();
        let mut origins: HashMap<(i64, u32), String> = HashMap::new();
        for (layer_rank, &(schema, layer)) in self.schemas().iter().enumerate() {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT w.scope, w.instance, p.pack, p.path, p.position, w.idx, o.fields,
                        (SELECT n.name FROM {schema}.name n WHERE n.hash = w.hash AND n.kind = 'object'), l.stem
                 FROM {schema}.live_winner w JOIN {schema}.package p ON p.id = w.package
                 JOIN {schema}.objd o ON o.hash = w.hash
                 LEFT JOIN {schema}.local_group l ON l.scope = w.scope
                 WHERE w.type = ?1 AND w.resource = 0"
            ))?;
            let rows = stmt.query_map([TypeId::OBJD.0], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, Vec<u8>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            })?;
            for row in rows {
                let (scope, instance, pack, path, position, idx, fields, name, stem) = row?;
                if let Entry::Vacant(slot) = objects.entry((scope, instance)) {
                    slot.insert(ObjectRow {
                        key: crate::xref::key_from(TypeId::OBJD, scope, instance, 0, stem),
                        scope,
                        layer,
                        pack,
                        path,
                        position,
                        idx,
                        origin: None,
                        name: name.filter(|n| !n.is_empty()),
                        catalog_name: None,
                        description: None,
                        translations: Vec::new(),
                        fields: fields
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|w| u16::from_le_bytes(*w))
                            .collect(),
                    });
                }
            }

            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT w.scope, w.instance, c.lang, c.name, c.description
                 FROM {schema}.live_winner w JOIN {schema}.catalog c ON c.hash = w.hash
                 WHERE w.type = ?1 AND w.resource = 0"
            ))?;
            let rows = stmt.query_map([TypeId::CTSS.0], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, u8>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })?;
            for row in rows {
                let (scope, instance, lang, name, description) = row?;
                let (layer, strings) = catalogs.entry((scope, instance)).or_insert((layer_rank, Vec::new()));
                if *layer == layer_rank {
                    strings.push((lang, name, description));
                }
            }

            if layer == Layer::Game {
                // SQLite takes the bare column from the row with the smallest pack order.
                let mut stmt = self.conn.prepare_cached(&format!(
                    "SELECT e.scope, e.instance, p.pack, MIN(p.pack_order)
                     FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                     WHERE e.type = ?1 AND p.role IN ('live', 'history')
                     GROUP BY e.scope, e.instance"
                ))?;
                let rows = stmt.query_map([TypeId::OBJD.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                for row in rows {
                    let (scope, instance, pack) = row?;
                    origins.insert((scope, instance), pack);
                }
            }
        }
        let mut out: Vec<ObjectRow> = objects
            .into_iter()
            .map(|(at, mut row)| {
                row.origin = origins.get(&at).cloned();
                let strings = u32::from(row.field(CATALOG_STRINGS_ID));
                if let Some((_, by_language)) = catalogs.get(&(row.scope, strings)) {
                    for (lang, name, description) in by_language {
                        if *lang == DEFAULT_LANGUAGE {
                            row.catalog_name = name.clone();
                            row.description = description.clone();
                        } else {
                            row.translations.push((*lang, name.clone(), description.clone()));
                        }
                    }
                }
                row
            })
            .collect();
        out.sort_by_key(|r| (r.scope, r.key.instance));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use plumb_resources::{Objd, objd};

    use super::*;
    use crate::scan::{Found, Role};
    use crate::testing::{key, live, package, scratch, strings};

    const CHAIRS: u32 = 0x7F00_0001;
    const LAMPS: u32 = 0x7F00_0002;

    fn object(name: &str, catalog: u16) -> Vec<u8> {
        let mut filename = [0; 64];
        filename[..name.len()].copy_from_slice(name.as_bytes());
        let mut fields = [0; objd::FIELD_COUNT];
        fields[objd::field::CATALOG_STRINGS_ID] = catalog;
        Objd {
            filename,
            fields,
            name: None,
            trailing: Vec::new(),
        }
        .to_bytes()
    }

    fn pack(path: &std::path::Path, pack: &'static str, pack_order: usize) -> Found {
        Found {
            pack_order,
            role: Role::Live,
            position: Some(pack_order),
            ..live(path, pack, 0)
        }
    }

    /// Each loaded object is its winning copy, user content's over the game's, with the first
    /// pack that has it and its catalog strings in US English and the other languages.
    #[test]
    fn objects_are_winners_with_their_catalog_strings() {
        let dir = scratch("catalog");
        let (base, ep, fix) = (
            dir.join("game/base.package"),
            dir.join("game/ep1.package"),
            dir.join("user/fix.package"),
        );
        package(
            &base,
            &[
                (key(TypeId::OBJD, CHAIRS, 0x41A7), object("Chair", 0x80)),
                (
                    key(TypeId::CTSS, CHAIRS, 0x80),
                    strings(&[(1, "Chair"), (1, "Sit on it"), (11, "Tuoli"), (11, "Istu")]),
                ),
            ],
        );
        package(&ep, &[(key(TypeId::OBJD, LAMPS, 0x41A8), object("Lamp", 0))]);
        package(&fix, &[(key(TypeId::OBJD, CHAIRS, 0x41A7), object("Chair fix", 0x80))]);
        let game_db = dir.join("game.db");
        let mut game = Index::open_writer(&game_db).unwrap();
        game.update(&[pack(&base, "Base", 0), pack(&ep, "EP1", 1)]).unwrap();
        game.derive(&[11]).unwrap();
        drop(game);
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[live(&fix, crate::scan::USER_PACK, 0)]).unwrap();
        user.derive(&[11]).unwrap();

        let objects = user.objects().unwrap();
        assert_eq!(objects.len(), 2);
        let (chair, lamp) = (&objects[0], &objects[1]);
        assert_eq!(chair.key.to_string(), "plumb:OBJD/7F000001/41A7");
        assert_eq!(
            (chair.layer, chair.name.as_deref(), chair.origin.as_deref()),
            (Layer::User, Some("Chair fix"), Some("Base"))
        );
        assert_eq!(
            (chair.catalog_name.as_deref(), chair.description.as_deref()),
            (Some("Chair"), Some("Sit on it"))
        );
        assert_eq!(
            chair.translations,
            [(11, Some("Tuoli".to_owned()), Some("Istu".to_owned()))]
        );
        assert_eq!(chair.field(CATALOG_STRINGS_ID), 0x80);
        assert_eq!(
            (lamp.layer, lamp.pack.as_str(), lamp.origin.as_deref()),
            (Layer::Game, "EP1", Some("EP1"))
        );
        assert_eq!(lamp.catalog_name, None);
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
