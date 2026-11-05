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
        // (scope, instance) → row, the topmost layer and the last registered package first.
        let mut objects: HashMap<(i64, u32), ObjectRow> = HashMap::new();
        // (scope, instance) → the winning copy's entry and its strings by language.
        type Strings = Vec<(u8, Option<String>, Option<String>)>;
        type Copy = (usize, i64, i64);
        let mut catalogs: HashMap<(i64, u32), (Copy, Strings)> = HashMap::new();
        let mut origins: HashMap<(i64, u32), String> = HashMap::new();
        for (layer_rank, &(schema, layer)) in self.schemas().iter().enumerate() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.scope, e.instance, p.pack, p.path, p.position, e.idx, o.fields,
                        (SELECT n.name FROM {schema}.name n WHERE n.hash = e.hash AND n.kind = 'object')
                 FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                 JOIN {schema}.objd o ON o.hash = e.hash
                 WHERE e.type = ?1 AND e.resource = 0 AND p.role = 'live'
                 ORDER BY p.position DESC, e.idx"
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
                ))
            })?;
            for row in rows {
                let (scope, instance, pack, path, position, idx, fields, name) = row?;
                if let Entry::Vacant(slot) = objects.entry((scope, instance)) {
                    slot.insert(ObjectRow {
                        key: self.key_of(TypeId::OBJD, scope, instance, 0)?,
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

            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.scope, e.instance, p.id, e.idx, c.lang, c.name, c.description
                 FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                 JOIN {schema}.catalog c ON c.hash = e.hash
                 WHERE e.type = ?1 AND e.resource = 0 AND p.role = 'live'
                 ORDER BY p.position DESC, e.idx"
            ))?;
            let rows = stmt.query_map([TypeId::CTSS.0], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, u8>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            })?;
            for row in rows {
                let (scope, instance, package, idx, lang, name, description) = row?;
                let copy = (layer_rank, package, idx);
                let (winner, strings) = catalogs.entry((scope, instance)).or_insert((copy, Vec::new()));
                if *winner == copy {
                    strings.push((lang, name, description));
                }
            }

            if layer == Layer::Game {
                // SQLite takes the bare column from the row with the smallest pack order.
                let mut stmt = self.conn.prepare(&format!(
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
