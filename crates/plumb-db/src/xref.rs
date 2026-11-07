//! Cross-references between loaded resources, resolved at query time from the stored
//! references ([`crate::derive`]): which group a private, semi-global or global reference lands
//! in depends on the referring entry's group and the semi-global library its GLOB names. Only
//! the winning copy of each key counts, so an overridden tree's calls don't show up.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use plumb_core::{Package, TypeId};
use rusqlite::{OptionalExtension, params};

use crate::derive::{BY_GUID, GLOBAL, OWN, PRIVATE, SEMIGLOBAL};
use crate::index::{Index, local_scope};
use crate::query::{GroupQuery, KeyQuery, Layer};

/// The group of global trees, constants and strings.
pub use plumb_core::GLOBAL_GROUP;

/// Packages an [`Index`] keeps open between reads.
#[derive(Default)]
pub(crate) struct OpenPackages(pub(crate) std::sync::Mutex<HashMap<String, std::sync::Arc<Package>>>);

/// Which groups use which semi-global libraries, from the loaded GLOBs.
#[derive(Debug, Default)]
pub struct Groups {
    semiglobal_of: HashMap<i64, i64>,
    users: HashMap<i64, Vec<i64>>,
}

impl Groups {
    pub fn semiglobal_of(&self, group: i64) -> Option<i64> {
        self.semiglobal_of.get(&group).copied()
    }

    pub fn is_semiglobal(&self, group: i64) -> bool {
        self.users.contains_key(&group)
    }

    /// The groups whose GLOB names the semi-global library `group`.
    pub fn users(&self, group: i64) -> &[i64] {
        self.users.get(&group).map_or(&[], Vec::as_slice)
    }

    /// The semi-global libraries: the groups some GLOB names.
    pub fn semiglobals(&self) -> impl Iterator<Item = i64> + '_ {
        self.users.keys().copied()
    }
}

/// The winning copy of a key.
#[derive(Debug, Clone)]
pub struct Winner {
    pub layer: Layer,
    pub schema: &'static str,
    pub path: String,
    pub pack: String,
    pub rel: String,
    /// The entry's place in its package's index.
    pub idx: usize,
    pub hash: [u8; 16],
}

/// A reference out of a resource.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub site: u32,
    pub via: String,
    pub type_id: TypeId,
    /// As stored: private, semi-global, global, own group or by GUID.
    pub scope: u8,
    pub instance: u32,
    pub sub: Option<u32>,
    /// The loaded keys it lands on: one, or several objects for a GUID; none when it depends on
    /// which object runs the tree, or nothing loaded has the key.
    pub targets: Vec<KeyQuery>,
    /// Whether the target depends on the object running the tree: a private or semi-global
    /// reference from shared code.
    pub depends_on_object: bool,
}

/// A loaded resource referring to a key.
#[derive(Debug, Clone)]
pub struct Incoming {
    pub key: KeyQuery,
    pub layer: Layer,
    pub package: String,
    pub pack: String,
    pub rel: String,
    pub site: u32,
    pub via: String,
    pub sub: Option<u32>,
    pub name: Option<String>,
}

fn group_scope(group: &GroupQuery) -> i64 {
    match group {
        GroupQuery::Group(g) => i64::from(*g),
        GroupQuery::Local(stem) => local_scope(stem),
    }
}

const GLOBAL_SCOPE: i64 = GLOBAL_GROUP as i64;

impl Index {
    /// The schemas to read, the topmost layer first.
    pub(crate) fn schemas(&self) -> &'static [(&'static str, Layer)] {
        if self.game {
            &[("main", Layer::User), ("game", Layer::Game)]
        } else {
            &[("main", Layer::Game)]
        }
    }

    pub fn groups(&self) -> Result<Groups> {
        let mut groups = Groups::default();
        // Lower layers first, so an upper layer's GLOB replaces one beneath it.
        for (schema, _) in self.schemas().iter().rev() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.scope, s.grp FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                 JOIN {schema}.semiglobal s ON s.hash = e.hash
                 WHERE e.type = ?1 AND p.role = 'live' ORDER BY p.position, e.idx DESC"
            ))?;
            let rows = stmt.query_map([TypeId::GLOB.0], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (group, semiglobal) = row?;
                groups.semiglobal_of.insert(group, semiglobal);
            }
        }
        for (&group, &semiglobal) in &groups.semiglobal_of {
            groups.users.entry(semiglobal).or_default().push(group);
        }
        Ok(groups)
    }

    /// The winning live copy of a key with exactly this resource word.
    pub fn winner(&self, type_id: TypeId, scope: i64, instance: u32, resource: u32) -> Result<Option<Winner>> {
        for &(schema, layer) in self.schemas() {
            let found = self
                .conn
                .query_row(
                    &format!(
                        "SELECT p.path, p.pack, p.rel, e.idx, w.hash FROM {schema}.entry e
                         JOIN {schema}.live_winner w ON w.package = e.package AND w.idx = e.idx
                         JOIN {schema}.package p ON p.id = e.package
                         WHERE e.type = ?1 AND e.scope = ?2 AND e.instance = ?3 AND e.resource = ?4"
                    ),
                    params![type_id.0, scope, instance, resource],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?;
            if let Some((path, pack, rel, idx, hash)) = found {
                return Ok(Some(Winner {
                    layer,
                    schema,
                    path,
                    pack,
                    rel,
                    idx,
                    hash,
                }));
            }
        }
        Ok(None)
    }

    /// The winning copy of `key`, with resource word 0 unless the key names one.
    pub fn winner_of(&self, key: &KeyQuery) -> Result<Option<Winner>> {
        self.winner(
            key.type_id,
            group_scope(&key.group),
            key.instance,
            key.resource.unwrap_or(0),
        )
    }

    /// The decompressed contents of a winning copy, read from its package. The package stays
    /// open for later reads until [`close_packages`](Self::close_packages).
    pub fn contents(&self, winner: &Winner) -> Result<Vec<u8>> {
        let package = self.package(&winner.path)?;
        let entry = package
            .entries
            .get(winner.idx)
            .ok_or_else(|| anyhow::anyhow!("{} has no entry {}", winner.path, winner.idx))?;
        Ok(package.read(entry)?.into_owned())
    }

    /// The package at `path`, opened once until [`close_packages`](Self::close_packages).
    pub fn package(&self, path: &str) -> Result<std::sync::Arc<Package>> {
        let mut open = self.open.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(p) = open.get(path) {
            return Ok(p.clone());
        }
        let p = std::sync::Arc::new(Package::open_mapped(path)?);
        open.insert(path.to_owned(), p.clone());
        Ok(p)
    }

    /// Closes the packages [`contents`](Self::contents) opened. A mapped file can't be replaced
    /// or deleted on Windows, so a long-lived connection closes them after each request.
    pub fn close_packages(&self) {
        self.open
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    /// The names of every semi-global library, by group.
    pub fn semiglobal_names(&self) -> Result<HashMap<i64, String>> {
        let mut out = HashMap::new();
        for (schema, _) in self.schemas() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT s.grp, n.name FROM {schema}.semiglobal s JOIN {schema}.name n ON n.hash = s.hash
                 WHERE n.kind = 'semiglobal'"
            ))?;
            for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
                let (group, name) = row?;
                out.entry(group).or_insert(name);
            }
        }
        Ok(out)
    }

    /// The name of the semi-global library `group`, from a GLOB naming it.
    pub fn semiglobal_name(&self, group: i64) -> Result<Option<String>> {
        for (schema, _) in self.schemas() {
            let name = self
                .conn
                .query_row(
                    &format!(
                        "SELECT n.name FROM {schema}.semiglobal s JOIN {schema}.name n ON n.hash = s.hash
                         WHERE s.grp = ?1 AND n.kind = 'semiglobal' LIMIT 1"
                    ),
                    [group],
                    |r| r.get(0),
                )
                .optional()?;
            if name.is_some() {
                return Ok(name);
            }
        }
        Ok(None)
    }

    /// The names stored for content `hash` in `schema`, by kind.
    pub fn names_of(&self, schema: &str, hash: &[u8; 16]) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT kind, name FROM {schema}.name WHERE hash = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map([hash], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The name of the contents with `hash`, from whichever index knows it.
    pub fn name_of_hash(&self, hash: &[u8; 16]) -> Result<Option<String>> {
        for (schema, _) in self.schemas() {
            if let Some((_, name)) = self.names_of(schema, hash)?.into_iter().next() {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    /// The name of the winning copy of `key`: a tree's, object's or constant table's.
    pub fn name_of(&self, key: &KeyQuery) -> Result<Option<String>> {
        let Some(w) = self.winner_of(key)? else { return Ok(None) };
        Ok(self.names_of(w.schema, &w.hash)?.into_iter().next().map(|(_, n)| n))
    }

    /// The key of an entry, with its local group named by file stem.
    /// The group with `scope` as key URIs write it: `7FD46CD0`, or `local:<file stem>`.
    pub fn group_text(&self, scope: i64) -> Result<String> {
        Ok(self.key_of(TypeId::BHAV, scope, 0, 0)?.group.to_string())
    }

    pub fn key_of(&self, type_id: TypeId, scope: i64, instance: u32, resource: u32) -> Result<KeyQuery> {
        let group = match u32::try_from(scope) {
            Ok(g) => GroupQuery::Group(g),
            Err(_) => {
                let mut stem = None;
                for (schema, _) in self.schemas() {
                    stem = self
                        .conn
                        .query_row(
                            &format!("SELECT stem FROM {schema}.local_group WHERE scope = ?1"),
                            [scope],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if stem.is_some() {
                        break;
                    }
                }
                GroupQuery::Local(stem.unwrap_or_default())
            }
        };
        Ok(KeyQuery {
            type_id,
            group,
            instance,
            resource: (resource != 0).then_some(resource),
        })
    }

    /// The loaded OBJDs defining `guid`, the winning copy of each key, in load order from the
    /// last, with the final pack's overrides first: the game uses the first.
    pub fn objects_with_guid(&self, guid: u32) -> Result<Vec<KeyQuery>> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (schema, _) in self.schemas() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT DISTINCT e.type, e.scope, e.instance, e.resource, e.hash,
                        lower(replace(p.path, char(92), '/')) LIKE '%/res/overrides/%'
                 FROM {schema}.guid g JOIN {schema}.entry e ON e.hash = g.hash
                 JOIN {schema}.package p ON p.id = e.package
                 WHERE g.guid = ?1 AND p.role = 'live'
                 ORDER BY p.position DESC, e.idx"
            ))?;
            let rows: Vec<(u32, i64, u32, u32, [u8; 16], bool)> = stmt
                .query_map([guid], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            for (type_id, scope, instance, resource, hash, overrides) in rows {
                let type_id = TypeId(type_id);
                if !seen.insert((scope, instance, resource)) {
                    continue;
                }
                if self
                    .winner(type_id, scope, instance, resource)?
                    .is_some_and(|w| w.hash == hash)
                {
                    out.push((overrides, self.key_of(type_id, scope, instance, resource)?));
                }
            }
        }
        // The final pack's overrides load after every other definition, user content included.
        out.sort_by_key(|(overrides, _)| !overrides);
        Ok(out.into_iter().map(|(_, key)| key).collect())
    }

    /// What the winning copy of `key` refers to, in site order.
    pub fn references_from(&self, key: &KeyQuery) -> Result<Vec<Outgoing>> {
        self.references_from_in(key, &self.groups()?)
    }

    /// [`Self::references_from`] with the library map read once by the caller.
    pub fn references_from_in(&self, key: &KeyQuery, groups: &Groups) -> Result<Vec<Outgoing>> {
        let Some(w) = self.winner_of(key)? else {
            return Ok(Vec::new());
        };
        let own = group_scope(&key.group);
        let shared = own == GLOBAL_SCOPE || groups.is_semiglobal(own);
        let mut stmt = self.conn.prepare(&format!(
            "SELECT site, via, type, scope, instance, sub FROM {}.ref WHERE hash = ?1 ORDER BY rowid",
            w.schema
        ))?;
        let rows: Vec<(u32, String, u32, u8, u32, Option<u32>)> = stmt
            .query_map([w.hash], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::new();
        for (site, via, type_id, scope, instance, sub) in rows {
            let type_id = TypeId(type_id);
            let group = match scope {
                GLOBAL => Some(GLOBAL_SCOPE),
                OWN => Some(own),
                PRIVATE if !shared => Some(own),
                SEMIGLOBAL => groups
                    .semiglobal_of(own)
                    .or_else(|| groups.is_semiglobal(own).then_some(own)),
                _ => None,
            };
            let depends_on_object = scope != BY_GUID && group.is_none();
            let targets = match (scope, group) {
                (BY_GUID, _) => self.objects_with_guid(instance)?,
                (_, Some(group)) => match self.winner(type_id, group, instance, 0)? {
                    Some(_) => vec![self.key_of(type_id, group, instance, 0)?],
                    None => Vec::new(),
                },
                _ => Vec::new(),
            };
            out.push(Outgoing {
                site,
                via,
                type_id,
                scope,
                instance,
                sub,
                targets,
                depends_on_object,
            });
        }
        Ok(out)
    }

    /// The winning copies of loaded keys that refer to `key`: for a tree its callers and the
    /// interactions and hooks running it, for a constant or string table its readers, for an
    /// object the trees naming its GUID.
    pub fn references_to(&self, key: &KeyQuery) -> Result<Vec<Incoming>> {
        self.references_to_in(key, &self.groups()?)
    }

    /// [`Self::references_to`] with the library map read once by the caller.
    pub fn references_to_in(&self, key: &KeyQuery, groups: &Groups) -> Result<Vec<Incoming>> {
        let target = group_scope(&key.group);
        // (stored scope, stored instance, referring groups; None for any)
        let mut wanted: Vec<(u8, u32, Option<Vec<i64>>)> = Vec::new();
        if key.type_id == TypeId::OBJD {
            let Some(w) = self.winner_of(key)? else {
                return Ok(Vec::new());
            };
            let guid: Option<u32> = self
                .conn
                .query_row(
                    &format!("SELECT guid FROM {}.guid WHERE hash = ?1", w.schema),
                    [w.hash],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(guid) = guid {
                wanted.push((BY_GUID, guid, None));
            }
        }
        wanted.push((OWN, key.instance, Some(vec![target])));
        if target == GLOBAL_SCOPE {
            wanted.push((GLOBAL, key.instance, None));
        } else if let Some(users) = groups.users.get(&target) {
            let mut from = users.clone();
            from.extend([target, GLOBAL_SCOPE]);
            wanted.push((SEMIGLOBAL, key.instance, Some(from)));
        } else {
            let mut from = vec![target, GLOBAL_SCOPE];
            from.extend(groups.semiglobal_of(target));
            wanted.push((PRIVATE, key.instance, Some(from)));
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for &(schema, layer) in self.schemas() {
            for (scope, instance, from) in &wanted {
                // Private and semi-global references count only from some groups.
                let groups = match from {
                    Some(f) => format!(
                        " AND l.from_scope IN ({})",
                        f.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")
                    ),
                    None => String::new(),
                };
                // `live_ref` holds the winners of this layer; a copy in an upper layer shadows one.
                let upper = match (schema, self.game) {
                    ("game", true) => {
                        " AND NOT EXISTS (SELECT 1 FROM main.entry e2 JOIN main.package p2 ON p2.id = e2.package
                           WHERE e2.type = e.type AND e2.scope = e.scope AND e2.instance = e.instance
                             AND e2.resource = e.resource AND p2.role = 'live' AND e2.hash IS NOT NULL)"
                    }
                    _ => "",
                };
                let mut stmt = self.conn.prepare(&format!(
                    "SELECT e.type, e.scope, e.instance, e.resource, e.hash, l.site, l.via, l.sub, p.path, p.pack, p.rel,
                            (SELECT n.name FROM {schema}.name n WHERE n.hash = e.hash ORDER BY n.id LIMIT 1)
                     FROM {schema}.live_ref l JOIN {schema}.entry e ON e.package = l.package AND e.idx = l.idx
                     JOIN {schema}.package p ON p.id = l.package
                     WHERE l.type = ?1 AND l.instance = ?2 AND l.scope = ?3{groups}{upper}
                     ORDER BY e.scope, e.instance, l.site"
                ))?;
                type Row = (
                    u32,
                    i64,
                    u32,
                    u32,
                    [u8; 16],
                    u32,
                    String,
                    Option<u32>,
                    String,
                    String,
                    String,
                    Option<String>,
                );
                let rows: Vec<Row> = stmt
                    .query_map(params![key.type_id.0, instance, scope], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                            r.get(9)?,
                            r.get(10)?,
                            r.get(11)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                for (type_id, scope, instance, resource, _hash, site, via, sub, path, pack, rel, name) in rows {
                    let k = (type_id, scope, instance, resource);
                    if !seen.insert((k, site, via.clone())) {
                        continue;
                    }
                    out.push(Incoming {
                        key: self.key_of(TypeId(type_id), scope, instance, resource)?,
                        layer,
                        package: path,
                        pack,
                        rel,
                        site,
                        via,
                        sub,
                        name,
                    });
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plumb_core::ResourceKey;
    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
    use plumb_core::hash::group_hash;
    use plumb_resources::bin::Filename;
    use plumb_resources::glob::GlobName;
    use plumb_resources::str::{StrEntry, StrFormat};
    use plumb_resources::{Glob, Objd, StrTable, objd};

    use super::*;
    use crate::scan::{Found, Role};

    const OBJECT: u32 = 0x7F00_0001;

    fn filename(name: &str) -> Filename {
        let mut f = [0; 64];
        f[..name.len()].copy_from_slice(name.as_bytes());
        f
    }

    fn tree(instance: u32, body: &str) -> Vec<u8> {
        let src = format!("bhav 0x{instance:04X} \"Tree {instance:X}\" {{\n{body}\n}}");
        simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes()
    }

    fn package(path: &Path, resources: &[(ResourceKey, Vec<u8>)]) {
        let mut writer = PackageWriter::new(IndexFormat::Long);
        for (key, data) in resources {
            writer.add(*key, data, Compression::None).unwrap();
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, writer.write().unwrap()).unwrap();
    }

    fn key(s: &str) -> KeyQuery {
        s.parse().unwrap()
    }

    fn keys(incoming: &[Incoming]) -> Vec<String> {
        let mut keys: Vec<String> = incoming.iter().map(|r| r.key.to_string()).collect();
        keys.sort();
        keys.dedup();
        keys
    }

    #[test]
    fn resolves_references_through_groups_and_overrides() {
        let dir = std::env::temp_dir().join(format!("plumb-db-xref-{}", std::process::id()));
        let semiglobal = group_hash(b"Test Globals");
        let bhav = |group, instance| ResourceKey::new(TypeId::BHAV, group, instance, 0);
        let glob = Glob {
            filename: filename("Semiglobal"),
            name: GlobName::Pascal {
                name: b"Test Globals".to_vec(),
                filler_len: 0,
            },
        };
        let mut thing = Objd {
            filename: filename("Thing"),
            fields: [0; objd::FIELD_COUNT],
            name: None,
            trailing: Vec::new(),
        };
        thing.fields[objd::field::GUID] = 0xCCDD;
        thing.fields[objd::field::GUID + 1] = 0xAABB;
        let strings = StrTable {
            filename: filename("Dialog"),
            format: StrFormat::LanguageCoded,
            entries: vec![StrEntry {
                language: 1,
                value: b"Hello there".to_vec(),
                description: Vec::new(),
            }],
            trailing: Vec::new(),
        };
        let game = dir.join("game/objects.package");
        package(
            &game,
            &[
                (ResourceKey::new(TypeId::GLOB, OBJECT, 0x80, 0), glob.to_bytes()),
                (ResourceKey::new(TypeId::OBJD, OBJECT, 0x41A7, 0), thing.to_bytes()),
                (ResourceKey::new(TypeId::STR, OBJECT, 0x12D, 0), strings.to_bytes()),
                (
                    bhav(OBJECT, 0x1000),
                    tree(
                        0x1000,
                        "    call semiglobal 0x2000 ()\n    call global 0x0105 ()\n    call private 0x1001 () -> true",
                    ),
                ),
                (bhav(OBJECT, 0x1001), tree(0x1001, "    temp[0] = 1 -> true")),
                (
                    bhav(semiglobal, 0x2000),
                    tree(0x2000, "    call private 0x1001 () -> true"),
                ),
                (bhav(GLOBAL_GROUP, 0x0105), tree(0x0105, "    temp[0] = 1 -> true")),
            ],
        );
        // A mod overrides the object's main tree with one that calls nothing.
        let downloads = dir.join("user/Downloads/fix.package");
        package(
            &downloads,
            &[(bhav(OBJECT, 0x1000), tree(0x1000, "    temp[0] = 2 -> true"))],
        );

        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        let live = |path: &Path, pack, position| Found {
            path: path.to_owned(),
            pack,
            pack_order: 0,
            rel: "Res/Objects/objects.package".to_owned(),
            role: Role::Live,
            position: Some(position),
        };
        index.update(&[live(&game, "Base", 0)]).unwrap();
        index.derive(&[]).unwrap();

        let from = index.references_from(&key("BHAV/7F000001/1000")).unwrap();
        let targets: Vec<String> = from.iter().map(|r| r.targets[0].to_string()).collect();
        assert_eq!(
            targets,
            [
                format!("plumb:BHAV/{semiglobal:08X}/2000"),
                "plumb:BHAV/7FD46CD0/105".to_owned(),
                "plumb:BHAV/7F000001/1001".to_owned(),
            ]
        );
        let shared = index
            .references_from(&key(&format!("BHAV/{semiglobal:08X}/2000")))
            .unwrap();
        assert!(shared[0].depends_on_object && shared[0].targets.is_empty());
        assert_eq!(
            keys(&index.references_to(&key("BHAV/7F000001/1001")).unwrap()),
            [
                "plumb:BHAV/7F000001/1000".to_owned(),
                format!("plumb:BHAV/{semiglobal:08X}/2000"),
            ],
            "the object's own tree and its semi-global library's"
        );
        assert_eq!(
            index.objects_with_guid(0xAABB_CCDD).unwrap(),
            [key("OBJD/7F000001/41A7")]
        );
        let hits = index.search("hello", 10, 1).unwrap();
        assert_eq!(
            (hits[0].key.to_string().as_str(), hits[0].index),
            ("plumb:STR#/7F000001/12D", Some(0))
        );
        assert_eq!(index.search("Thing", 10, 1).unwrap()[0].kind, "object");
        drop(index);

        // With the mod on top, the overridden tree's calls no longer count.
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.update(&[live(&downloads, "User", 0)]).unwrap();
        user.derive(&[]).unwrap();
        user.attach_game(&dir.join("game.db")).unwrap();
        assert!(user.references_to(&key("BHAV/7FD46CD0/105")).unwrap().is_empty());
        assert_eq!(user.references_from(&key("BHAV/7F000001/1000")).unwrap().len(), 0);
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
