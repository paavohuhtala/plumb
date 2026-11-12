//! What a pack changed: each resource key its files hold, compared with the newest earlier
//! pack's copy of it. A pack's page lists them as its history: keys it adds and keys whose
//! contents it changes; keys it ships unchanged are counted.

use std::cmp::Reverse;
use std::collections::HashMap;

use anyhow::{Result, bail};
use plumb_core::TypeId;
use rusqlite::{OptionalExtension, params};

use crate::index::Index;
use crate::query::KeyQuery;
use crate::scan::USER_PACK;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackChangeKind {
    /// No earlier pack has the key.
    Added,
    /// An earlier pack has the key with other contents.
    Changed,
}

/// A key a pack adds or changes, with the pack's copy of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackChange {
    pub key: KeyQuery,
    pub kind: PackChangeKind,
    /// The package holding the pack's copy.
    pub path: String,
    /// The contents of the pack's copy.
    pub hash: [u8; 16],
    /// The contents' name: a tree's, an object's or a constant table's.
    pub name: Option<String>,
    /// The newest earlier pack with the key and its contents; `None` for an added key.
    pub before: Option<(String, [u8; 16])>,
    /// How many fields differ, if the two copies' fields were compared when the index was
    /// updated.
    pub fields: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackChanges {
    pub pack: String,
    pub added: usize,
    pub changed: usize,
    /// Keys whose contents are the newest earlier copy's.
    pub unchanged: usize,
    /// The added and changed keys, in key order.
    pub changes: Vec<PackChange>,
}

/// A key as the entry table stores it.
type KeyParts = (u32, i64, u32, u32);

/// One pack's copy of a key, with what ranks it among the copies the game loads: the newest
/// pack's first, then a live copy at the highest position, then a history copy, then the first
/// package and entry.
#[derive(Debug, Clone, Copy)]
struct PackCopy {
    rank: (Reverse<i64>, bool, Reverse<i64>, i64, i64),
    pack_order: i64,
    package: i64,
    hash: [u8; 16],
}

impl PackCopy {
    fn of(pack_order: i64, role: &str, position: Option<i64>, package: i64, idx: i64, hash: [u8; 16]) -> Self {
        Self {
            rank: (
                Reverse(pack_order),
                role != "live",
                Reverse(position.unwrap_or(0)),
                package,
                idx,
            ),
            pack_order,
            package,
            hash,
        }
    }
}

impl Index {
    /// What the game pack `pack` (`Base`, `EP1`, …) adds and changes, read from the game index.
    /// A pack's copies of a key are those in its live and history packages; the one it
    /// contributes is the one the game would load from it.
    pub fn pack_changes(&self, pack: &str) -> Result<PackChanges> {
        if pack == USER_PACK {
            bail!("{pack} is user content, not a pack of the game");
        }
        let schema = if self.game { "game" } else { "main" };
        let packs = self.schema_packs(schema)?;
        let Some(&(_, pack_order)) = packs.iter().find(|(code, _)| code == pack) else {
            bail!("the game index has no pack {pack}");
        };

        // The pack's own copy of each key, and the package holding it.
        let mut own: HashMap<KeyParts, PackCopy> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT e.type, e.scope, e.instance, e.resource, p.role, p.position, p.id, e.idx, e.hash
                 FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                 WHERE p.pack = ?1 AND p.role IN ('live', 'history') AND e.hash IS NOT NULL"
            ))?;
            let mut rows = stmt.query([pack])?;
            while let Some(r) = rows.next()? {
                let key: KeyParts = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                let copy = PackCopy::of(
                    pack_order,
                    &r.get::<_, String>(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                );
                own.entry(key)
                    .and_modify(|c| {
                        if copy.rank < c.rank {
                            *c = copy;
                        }
                    })
                    .or_insert(copy);
            }
        }

        // The newest earlier pack's copy of each of them.
        let mut before: HashMap<KeyParts, PackCopy> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT e.type, e.scope, e.instance, e.resource, p.pack_order, p.role, p.position, p.id, e.idx, e.hash
                 FROM {schema}.entry e JOIN {schema}.package p ON p.id = e.package
                 WHERE p.pack_order < ?1 AND p.role IN ('live', 'history') AND e.hash IS NOT NULL"
            ))?;
            let mut rows = stmt.query([pack_order])?;
            while let Some(r) = rows.next()? {
                let key: KeyParts = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                if !own.contains_key(&key) {
                    continue;
                }
                let copy = PackCopy::of(
                    r.get(4)?,
                    &r.get::<_, String>(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                );
                before
                    .entry(key)
                    .and_modify(|c| {
                        if copy.rank < c.rank {
                            *c = copy;
                        }
                    })
                    .or_insert(copy);
            }
        }

        let stems: HashMap<i64, String> = {
            let mut stmt = self
                .conn
                .prepare_cached(&format!("SELECT scope, stem FROM {schema}.local_group"))?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let paths: HashMap<i64, String> = {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT id, path FROM {schema}.package WHERE pack = ?1 AND role IN ('live', 'history')"
            ))?;
            let rows = stmt.query_map([pack], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let order_packs: HashMap<i64, &str> = packs.iter().map(|(code, order)| (*order, code.as_str())).collect();
        let mut name_of = self.conn.prepare_cached(&format!(
            "SELECT name FROM {schema}.name WHERE hash = ?1 ORDER BY id LIMIT 1"
        ))?;
        let mut fields_of = self.conn.prepare_cached(&format!(
            "SELECT changes FROM {schema}.diffed WHERE old = ?1 AND new = ?2"
        ))?;

        let mut out = PackChanges {
            pack: pack.to_owned(),
            added: 0,
            changed: 0,
            unchanged: 0,
            changes: Vec::new(),
        };
        for (key @ &(type_id, scope, instance, resource), copy) in &own {
            let (kind, earlier) = match before.get(key) {
                None => (PackChangeKind::Added, None),
                Some(b) if b.hash == copy.hash => {
                    out.unchanged += 1;
                    continue;
                }
                Some(b) => (PackChangeKind::Changed, Some(b)),
            };
            match kind {
                PackChangeKind::Added => out.added += 1,
                PackChangeKind::Changed => out.changed += 1,
            }
            let name: Option<String> = name_of.query_row([copy.hash], |r| r.get(0)).optional()?;
            let fields = match earlier {
                Some(b) => fields_of
                    .query_row(params![b.hash, copy.hash], |r| r.get::<_, Option<u32>>(0))
                    .optional()?
                    .flatten(),
                None => None,
            };
            out.changes.push(PackChange {
                key: crate::xref::key_from(TypeId(type_id), scope, instance, resource, stems.get(&scope).cloned()),
                kind,
                path: paths.get(&copy.package).cloned().unwrap_or_default(),
                hash: copy.hash,
                name: name.filter(|n| !n.is_empty()),
                before: earlier.map(|b| {
                    (
                        order_packs
                            .get(&b.pack_order)
                            .map_or_else(String::new, |p| (*p).to_owned()),
                        b.hash,
                    )
                }),
                fields,
            });
        }
        let sort_key = |c: &PackChange| {
            let (type_id, scope, instance, resource) = (
                c.key.type_id.0,
                match &c.key.group {
                    crate::query::GroupQuery::Group(g) => i64::from(*g),
                    crate::query::GroupQuery::Local(stem) => crate::index::local_scope(stem),
                },
                c.key.instance,
                c.key.resource.unwrap_or(0),
            );
            (type_id, scope, instance, resource)
        };
        out.changes.sort_by_key(sort_key);
        Ok(out)
    }

    /// The game packs of `schema` with a live or history package: (code, release order).
    fn schema_packs(&self, schema: &str) -> Result<Vec<(String, i64)>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT pack, pack_order FROM {schema}.package WHERE role IN ('live', 'history')
             GROUP BY pack, pack_order ORDER BY pack_order"
        ))?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plumb_core::TypeId;
    use plumb_resources::{Objd, objd};

    use super::*;
    use crate::scan::{Found, Role};
    use crate::testing::{key, package, scratch};

    const GROUP: u32 = 0x7F00_0001;

    fn object(name: &str, price: u16) -> Vec<u8> {
        let mut filename = [0; 64];
        filename[..name.len()].copy_from_slice(name.as_bytes());
        let mut fields = [0; objd::FIELD_COUNT];
        fields[objd::field::PRICE] = price;
        Objd {
            filename,
            fields,
            name: None,
            trailing: Vec::new(),
        }
        .to_bytes()
    }

    fn found(path: &Path, pack: &'static str, pack_order: usize, rel: &str, role: Role) -> Found {
        Found {
            path: path.to_owned(),
            pack,
            pack_order,
            rel: rel.to_owned(),
            role,
            position: (role == Role::Live).then_some(pack_order),
        }
    }

    fn change(changes: &PackChanges, instance: u32, type_id: TypeId) -> &PackChange {
        changes
            .changes
            .iter()
            .find(|c| c.key.type_id == type_id && c.key.instance == instance)
            .unwrap_or_else(|| panic!("no change of {instance:X}"))
    }

    /// Packs 1 and 2 ship their files as history copies and pack 3's are live; the cumulative
    /// copies count as changes only where they differ from the pack before, an identical re-ship
    /// is only counted, and a key in two live packages is compared with the newest earlier one.
    #[test]
    fn a_pack_adds_and_changes_against_the_packs_before() {
        let dir = scratch("packs");
        let objects = "Res/Objects/objects.package";
        let (base, ep1, ep2) = (
            dir.join("Base/objects.package"),
            dir.join("EP1/objects.package"),
            dir.join("EP2/objects.package"),
        );
        let (base3d, ep2_3d) = (dir.join("Base/Sims3D.package"), dir.join("EP2/Sims3D.package"));
        // A: shipped unchanged throughout. B: changed by EP1, re-shipped identically by EP2.
        // C: changed by EP2. D: added by EP1. E: added by EP2.
        package(
            &base,
            &[
                (key(TypeId::OBJD, GROUP, 0xA), object("A", 100)),
                (key(TypeId::OBJD, GROUP, 0xB), object("B", 100)),
                (key(TypeId::OBJD, GROUP, 0xC), object("C", 100)),
            ],
        );
        package(
            &ep1,
            &[
                (key(TypeId::OBJD, GROUP, 0xA), object("A", 100)),
                (key(TypeId::OBJD, GROUP, 0xB), object("B", 200)),
                (key(TypeId::OBJD, GROUP, 0xC), object("C", 100)),
                (key(TypeId::OBJD, GROUP, 0xD), object("D", 100)),
            ],
        );
        package(
            &ep2,
            &[
                (key(TypeId::OBJD, GROUP, 0xA), object("A", 100)),
                (key(TypeId::OBJD, GROUP, 0xB), object("B", 200)),
                (key(TypeId::OBJD, GROUP, 0xC), object("C", 300)),
                (key(TypeId::OBJD, GROUP, 0xD), object("D", 100)),
                (key(TypeId::OBJD, GROUP, 0xE), object("E", 100)),
            ],
        );
        // A live file two packs ship: a tree changed by the later one.
        package(
            &base3d,
            &[(key(TypeId::BHAV, GROUP, 0x1000), crate::testing::tree(0x1000, "Old"))],
        );
        package(
            &ep2_3d,
            &[(key(TypeId::BHAV, GROUP, 0x1000), crate::testing::tree(0x1000, "New"))],
        );

        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index
            .update(&[
                found(&base, "Base", 0, objects, Role::History),
                found(&ep1, "EP1", 1, objects, Role::History),
                found(&ep2, "EP2", 2, objects, Role::Live),
                found(&base3d, "Base", 0, "Res/Sims3D/Sims3D.package", Role::Live),
                found(&ep2_3d, "EP2", 2, "Res/Sims3D/Sims3D.package", Role::Live),
            ])
            .unwrap();
        index.derive(&[]).unwrap();
        index.diff_history().unwrap();
        drop(index);
        let index = Index::open(&dir.join("game.db")).unwrap();

        let base_changes = index.pack_changes("Base").unwrap();
        assert_eq!(
            (base_changes.added, base_changes.changed, base_changes.unchanged),
            (4, 0, 0),
            "the first pack adds everything"
        );

        let ep1_changes = index.pack_changes("EP1").unwrap();
        assert_eq!(
            (ep1_changes.added, ep1_changes.changed, ep1_changes.unchanged),
            (1, 1, 2)
        );
        let b = change(&ep1_changes, 0xB, TypeId::OBJD);
        assert_eq!(b.kind, PackChangeKind::Changed);
        assert_eq!(b.before.as_ref().map(|(p, _)| p.as_str()), Some("Base"));
        assert_eq!(b.fields, Some(1), "the price");
        assert_eq!(b.name.as_deref(), Some("B"));
        assert!(b.path.ends_with("objects.package"));
        let d = change(&ep1_changes, 0xD, TypeId::OBJD);
        assert_eq!(
            (d.kind, d.before.clone(), d.fields),
            (PackChangeKind::Added, None, None)
        );

        let ep2_changes = index.pack_changes("EP2").unwrap();
        assert_eq!(
            (ep2_changes.added, ep2_changes.changed, ep2_changes.unchanged),
            (1, 2, 3),
            "E is added; C and the tree change; A, B and D are re-shipped"
        );
        let c = change(&ep2_changes, 0xC, TypeId::OBJD);
        assert_eq!(c.before.as_ref().map(|(p, _)| p.as_str()), Some("EP1"));
        assert_eq!(c.fields, Some(1));
        let tree = change(&ep2_changes, 0x1000, TypeId::BHAV);
        assert_eq!(tree.before.as_ref().map(|(p, _)| p.as_str()), Some("Base"));
        assert_eq!(tree.fields, None, "live copies of a file are not compared");
        assert_eq!(tree.name.as_deref(), Some("New"));
        assert_eq!(
            ep2_changes
                .changes
                .iter()
                .map(|c| c.key.to_string())
                .collect::<Vec<_>>(),
            [
                "plumb:BHAV/7F000001/1000",
                "plumb:OBJD/7F000001/C",
                "plumb:OBJD/7F000001/E"
            ],
            "in key order"
        );

        assert!(index.pack_changes("EP9").is_err(), "no such pack");
        assert!(index.pack_changes(USER_PACK).is_err(), "not a pack of the game");
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// With a user index over the game's, a pack's changes are the game's.
    #[test]
    fn a_user_index_reads_the_games() {
        let dir = scratch("packs-user");
        let (base, ep1, fix) = (
            dir.join("Base/objects.package"),
            dir.join("EP1/objects.package"),
            dir.join("user/fix.package"),
        );
        package(&base, &[(key(TypeId::OBJD, GROUP, 0xA), object("A", 100))]);
        package(&ep1, &[(key(TypeId::OBJD, GROUP, 0xA), object("A", 200))]);
        package(&fix, &[(key(TypeId::OBJD, GROUP, 0xA), object("A", 999))]);
        let game_db = dir.join("game.db");
        let mut game = Index::open_writer(&game_db).unwrap();
        let rel = "Res/Objects/objects.package";
        game.update(&[
            found(&base, "Base", 0, rel, Role::Live),
            found(&ep1, "EP1", 1, rel, Role::Live),
        ])
        .unwrap();
        game.derive(&[]).unwrap();
        drop(game);
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[crate::testing::live(&fix, USER_PACK, 0)]).unwrap();
        let changes = user.pack_changes("EP1").unwrap();
        assert_eq!((changes.added, changes.changed, changes.unchanged), (0, 1, 0));
        assert_eq!(
            changes.changes[0].before.as_ref().map(|(p, _)| p.as_str()),
            Some("Base")
        );
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Changes of the real game index, timed. `PLUMB_GAME_INDEX` names a game index to read.
    #[test]
    #[ignore = "needs a game index: PLUMB_GAME_INDEX"]
    fn real_game_index_timings() {
        let Some(path) = std::env::var_os("PLUMB_GAME_INDEX") else {
            panic!("PLUMB_GAME_INDEX is not set");
        };
        let index = Index::open(Path::new(&path)).unwrap();
        for pack in ["EP1", "EP8", "SP9"] {
            let start = std::time::Instant::now();
            let changes = index.pack_changes(pack).unwrap();
            println!(
                "{pack}: {} added, {} changed, {} unchanged in {:.0} ms",
                changes.added,
                changes.changed,
                changes.unchanged,
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}
