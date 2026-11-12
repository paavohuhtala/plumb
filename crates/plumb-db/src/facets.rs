//! What a listing of one resource type shows of each resource besides its key: a tree's
//! arguments, locals, nodes and callers, an object's catalog name, price and kind, a string
//! table's size and first string, a texture's format, size and mip levels. Read from the facets
//! stored with the derived tables ([`crate::derive`]) and from the object and cross-reference
//! queries, for the winning copy of each key.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use plumb_core::TypeId;
use plumb_resources::objd::field;
use plumb_resources::txtr::format_name;
use rusqlite::Row;

use crate::derive::{GLOBAL, OWN, PRIVATE, SEMIGLOBAL};
use crate::index::Index;
use crate::xref::GLOBAL_GROUP;

/// How a column's values are shown and filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FacetKind {
    Number,
    Text,
    /// Few distinct values, filtered by choosing among them; the values are text.
    Choice,
    Size,
}

/// A column a type's listing can show. Ids are stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FacetColumn {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: FacetKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FacetValue {
    Number(i64),
    Text(String),
    Size(u32, u32),
}

/// A winning copy's values, one per column of [`Facets::columns`]; `None` where the resource
/// doesn't have one (it didn't parse, or isn't derived yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetRow {
    /// The key's group as entries store it.
    pub scope: i64,
    pub instance: u32,
    pub resource: u32,
    pub hash: [u8; 16],
    pub values: Vec<Option<FacetValue>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facets {
    pub columns: &'static [FacetColumn],
    /// In key order.
    pub rows: Vec<FacetRow>,
}

const fn column(id: &'static str, label: &'static str, kind: FacetKind) -> FacetColumn {
    FacetColumn { id, label, kind }
}

const TREE: &[FacetColumn] = &[
    column("args", "Args", FacetKind::Number),
    column("locals", "Locals", FacetKind::Number),
    column("nodes", "Nodes", FacetKind::Number),
    column("callers", "Callers", FacetKind::Number),
];
const OBJECT: &[FacetColumn] = &[
    column("catalog_name", "Catalog name", FacetKind::Text),
    column("price", "Price", FacetKind::Number),
    column("kind", "Kind", FacetKind::Choice),
];
const STRINGS: &[FacetColumn] = &[
    column("entries", "Strings", FacetKind::Number),
    column("first", "First string", FacetKind::Text),
];
const TEXTURE: &[FacetColumn] = &[
    column("format", "Format", FacetKind::Choice),
    column("size", "Size", FacetKind::Size),
    column("mips", "Mips", FacetKind::Number),
];

/// The columns of `type_id`'s listing; none if the type has no facets.
pub fn facet_columns(type_id: TypeId) -> &'static [FacetColumn] {
    match type_id {
        TypeId::BHAV => TREE,
        TypeId::OBJD => OBJECT,
        TypeId::STR | TypeId::CTSS | TypeId::TTAS => STRINGS,
        TypeId::TXTR => TEXTURE,
        _ => &[],
    }
}

fn number<T: Into<i64>>(v: Option<T>) -> Option<FacetValue> {
    v.map(|v| FacetValue::Number(v.into()))
}

impl Index {
    /// Each winning live copy of a `type_id` key, user content's over the game's, with the values
    /// of [`facet_columns`]; `None` for a type without facets.
    pub fn facets(&self, type_id: TypeId) -> Result<Option<Facets>> {
        let columns = facet_columns(type_id);
        if columns.is_empty() {
            return Ok(None);
        }
        let mut rows = match type_id {
            TypeId::OBJD => self.object_facets()?,
            _ => self.derived_facets(type_id)?,
        };
        if type_id == TypeId::BHAV {
            let targets: Vec<(i64, u32)> = rows.iter().map(|r| (r.scope, r.instance)).collect();
            let counts = self.caller_counts(&targets)?;
            for row in &mut rows {
                let n = counts.get(&(row.scope, row.instance)).copied().unwrap_or(0);
                row.values.push(Some(FacetValue::Number(n as i64)));
            }
        }
        rows.sort_by_key(|r| (r.scope, r.instance, r.resource));
        Ok(Some(Facets { columns, rows }))
    }

    /// Rows read from the type's facet table, joined to each layer's winners by content.
    fn derived_facets(&self, type_id: TypeId) -> Result<Vec<FacetRow>> {
        let (table, select): (&str, &str) = match type_id {
            TypeId::BHAV => ("bhav_facet", "f.args, f.locals, f.nodes"),
            TypeId::TXTR => ("txtr_facet", "f.format, f.width, f.height, f.mips"),
            _ => ("strings_facet", "f.entries, f.first"),
        };
        let values = |r: &Row| -> rusqlite::Result<Vec<Option<FacetValue>>> {
            Ok(match type_id {
                TypeId::BHAV => (4..7)
                    .map(|i| Ok(number(r.get::<_, Option<i64>>(i)?)))
                    .collect::<rusqlite::Result<_>>()?,
                TypeId::TXTR => {
                    let format: Option<u32> = r.get(4)?;
                    let (width, height): (Option<u32>, Option<u32>) = (r.get(5)?, r.get(6)?);
                    vec![
                        format.map(|f| FacetValue::Text(format_name(f).to_owned())),
                        width.zip(height).map(|(w, h)| FacetValue::Size(w, h)),
                        number(r.get::<_, Option<i64>>(7)?),
                    ]
                }
                _ => vec![
                    number(r.get::<_, Option<i64>>(4)?),
                    r.get::<_, Option<String>>(5)?.map(FacetValue::Text),
                ],
            })
        };
        let mut out = Vec::new();
        for &(schema, _) in self.schemas() {
            // A game copy loses to a user copy of its key.
            let upper = if schema == "game" {
                format!(" AND {}", crate::live::not_overridden("w"))
            } else {
                String::new()
            };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT w.scope, w.instance, w.resource, w.hash, {select}
                 FROM {schema}.live_winner w LEFT JOIN {schema}.{table} f ON f.hash = w.hash
                 WHERE w.type = ?1{upper}"
            ))?;
            let mut rows = stmt.query([type_id.0])?;
            while let Some(r) = rows.next()? {
                out.push(FacetRow {
                    scope: r.get(0)?,
                    instance: r.get(1)?,
                    resource: r.get(2)?,
                    hash: r.get(3)?,
                    values: values(r)?,
                });
            }
        }
        Ok(out)
    }

    /// An object's catalog name, price and kind, from [`Index::objects`].
    fn object_facets(&self) -> Result<Vec<FacetRow>> {
        let objects: HashMap<(i64, u32), _> = self
            .objects()?
            .into_iter()
            .map(|o| ((o.scope, o.key.instance), o))
            .collect();
        Ok(self
            .live_of_type(TypeId::OBJD)?
            .into_iter()
            .map(|c| {
                let object = (c.resource == 0).then(|| objects.get(&(c.scope, c.instance))).flatten();
                let values = match object {
                    Some(o) => {
                        let kind = o.field(field::TYPE);
                        vec![
                            o.catalog_name.clone().map(FacetValue::Text),
                            Some(FacetValue::Number(i64::from(o.field(field::PRICE)))),
                            Some(FacetValue::Text(
                                simantics_asm::forms::objd::object_type_name(kind)
                                    .map_or_else(|| format!("0x{kind:X}"), str::to_owned),
                            )),
                        ]
                    }
                    None => vec![None, None, None],
                };
                FacetRow {
                    scope: c.scope,
                    instance: c.instance,
                    resource: c.resource,
                    hash: c.hash,
                    values,
                }
            })
            .collect())
    }

    /// For each `(group, instance)` of a tree, the number of distinct winning resources that
    /// refer to it: the referrers [`Index::references_to`] lists, counted once however many
    /// nodes, interactions or hooks refer.
    fn caller_counts(&self, targets: &[(i64, u32)]) -> Result<HashMap<(i64, u32), usize>> {
        let groups = self.groups()?;
        // Referring resources as numbers, and which of them make a reference of each kind to
        // an instance from each group.
        let mut ids: HashMap<(u32, i64, u32, u32), u32> = HashMap::new();
        let mut by_from: HashMap<(u8, u32, i64), Vec<u32>> = HashMap::new();
        let mut froms: HashMap<(u8, u32), HashSet<i64>> = HashMap::new();
        for &(schema, _) in self.schemas() {
            let upper = if schema == "game" && self.game {
                format!(" AND {}", crate::live::not_overridden("w"))
            } else {
                String::new()
            };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT l.scope, l.instance, l.from_scope, w.type, w.scope, w.instance, w.resource
                 FROM {schema}.live_ref l JOIN {schema}.live_winner w ON w.package = l.package AND w.idx = l.idx
                 WHERE l.type = ?1{upper}"
            ))?;
            let mut rows = stmt.query([TypeId::BHAV.0])?;
            while let Some(r) = rows.next()? {
                let (code, instance, from): (u8, u32, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
                let referrer: (u32, i64, u32, u32) = (r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?);
                let next = ids.len() as u32;
                let id = *ids.entry(referrer).or_insert(next);
                by_from.entry((code, instance, from)).or_default().push(id);
                froms.entry((code, instance)).or_default().insert(from);
            }
        }
        for list in by_from.values_mut() {
            list.sort_unstable();
            list.dedup();
        }
        let global = i64::from(GLOBAL_GROUP);
        let mut counts = HashMap::new();
        for &(group, instance) in targets {
            // The referring groups each kind of reference counts from: the rules of
            // `references_to_in`.
            let mut wanted: Vec<(u8, i64)> = vec![(OWN, group)];
            if group == global {
                wanted.extend(
                    froms
                        .get(&(GLOBAL, instance))
                        .into_iter()
                        .flatten()
                        .map(|&f| (GLOBAL, f)),
                );
            } else if groups.is_semiglobal(group) {
                wanted.extend(groups.users(group).iter().map(|&f| (SEMIGLOBAL, f)));
                wanted.extend([(SEMIGLOBAL, group), (SEMIGLOBAL, global)]);
            } else {
                wanted.extend([(PRIVATE, group), (PRIVATE, global)]);
                wanted.extend(groups.semiglobal_of(group).map(|f| (PRIVATE, f)));
            }
            let mut referrers: Vec<u32> = wanted
                .iter()
                .filter_map(|&(code, from)| by_from.get(&(code, instance, from)))
                .flatten()
                .copied()
                .collect();
            referrers.sort_unstable();
            referrers.dedup();
            counts.insert((group, instance), referrers.len());
        }
        Ok(counts)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plumb_core::hash::group_hash;
    use plumb_resources::bin::Put;
    use plumb_resources::glob::GlobName;
    use plumb_resources::rcol::put_net;
    use plumb_resources::ttab::{Interaction, Table, TtabBody};
    use plumb_resources::{Glob, Objd, Ttab, objd};

    use super::*;
    use crate::scan::Found;
    use crate::testing::{key, live, package, scratch, strings, tree};

    const OBJECT: u32 = 0x7F00_0001;
    const OTHER: u32 = 0x7F00_0002;
    const GLOBAL: u32 = GLOBAL_GROUP;

    fn filename(name: &str) -> [u8; 64] {
        let mut f = [0; 64];
        f[..name.len()].copy_from_slice(name.as_bytes());
        f
    }

    /// A tree named after its instance, with `body`.
    fn body_tree(instance: u32, header: &str, body: &str) -> Vec<u8> {
        let src = format!("bhav 0x{instance:04X} \"Tree {instance:X}\" {{\n{header}\n{body}\n}}");
        simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes()
    }

    fn object(name: &str, kind: u16, price: u16, catalog: u16, table: u16) -> Vec<u8> {
        let mut fields = [0; objd::FIELD_COUNT];
        fields[objd::field::TYPE] = kind;
        fields[objd::field::PRICE] = price;
        fields[objd::field::CATALOG_STRINGS_ID] = catalog;
        fields[objd::field::INTERACTION_TABLE_ID] = table;
        Objd {
            filename: filename(name),
            fields,
            name: None,
            trailing: Vec::new(),
        }
        .to_bytes()
    }

    /// A version 9 TXTR of one image with `levels` inline mip levels.
    fn texture(width: u32, height: u32, format: u32, levels: u32) -> Vec<u8> {
        let mut out = Vec::new();
        out.put_u32(0); // links
        out.put_u32(1); // blocks
        out.put_u32(0x1C4A_276C);
        put_net(&mut out, b"cImageData");
        out.put_u32(0); // block id
        out.put_u32(9); // version
        put_net(&mut out, b"cSGResource");
        out.put_u32(0);
        out.put_u32(2);
        put_net(&mut out, b"texture");
        out.put_u32(width);
        out.put_u32(height);
        out.put_u32(format);
        out.put_u32(levels);
        out.put_f32(1.0);
        out.put_u32(1); // images
        out.put_u32(0);
        put_net(&mut out, b"");
        out.put_u32(levels);
        for _ in 0..levels {
            out.put_u8(0);
            out.put_u32(4);
            out.extend_from_slice(&[0; 4]);
        }
        out.put_u32(0); // colour
        out.put_f32(10.0);
        out
    }

    fn ttab(actions: &[u16]) -> Vec<u8> {
        Ttab {
            filename: filename("Interactions"),
            body: TtabBody::Table(Table {
                legacy: false,
                format: 0x54,
                unknown: 0,
                interactions: actions
                    .iter()
                    .map(|&action| Interaction {
                        action,
                        join_index: u32::MAX,
                        ..Default::default()
                    })
                    .collect(),
                name: None,
                trailing: Vec::new(),
            }),
        }
        .to_bytes()
    }

    fn glob(name: &str) -> Vec<u8> {
        Glob {
            filename: filename("Semiglobal"),
            name: GlobName::Pascal {
                name: name.as_bytes().to_vec(),
                filler_len: 0,
            },
        }
        .to_bytes()
    }

    fn value(facets: &Facets, id: &str, instance: u32) -> Option<FacetValue> {
        let column = facets.columns.iter().position(|c| c.id == id).unwrap();
        let row = facets.rows.iter().find(|r| r.instance == instance).unwrap();
        row.values[column].clone()
    }

    fn found(path: &Path, pack: &'static str, order: usize) -> Found {
        Found {
            pack_order: order,
            ..live(path, pack, order)
        }
    }

    #[test]
    fn types_without_facets_have_no_columns() {
        assert!(facet_columns(TypeId::BCON).is_empty());
        let columns: Vec<&str> = facet_columns(TypeId::BHAV).iter().map(|c| c.id).collect();
        assert_eq!(columns, ["args", "locals", "nodes", "callers"]);
    }

    /// Derived facets of trees, string tables and textures, an object's from its fields and
    /// catalog strings; a type without facets has none.
    #[test]
    fn facets_of_each_type() {
        let dir = scratch("facets-types");
        let pack = dir.join("game/base.package");
        let object_bytes = object("Chair", 4, 250, 0x80, 0);
        package(
            &pack,
            &[
                (
                    key(TypeId::BHAV, OBJECT, 0x1000),
                    body_tree(
                        0x1000,
                        "    args 2\n    locals 3",
                        "    temp[0] = 1\n    temp[1] = 2 -> true",
                    ),
                ),
                (key(TypeId::OBJD, OBJECT, 0x41A7), object_bytes),
                (key(TypeId::OBJD, OBJECT, 0x41A8), object("Odd", 77, 0, 0, 0)),
                (
                    key(TypeId::CTSS, OBJECT, 0x80),
                    strings(&[(1, "Chair"), (1, "Sit on it"), (11, "Tuoli")]),
                ),
                (
                    key(TypeId::STR, OBJECT, 0x81),
                    strings(&[(1, "x".repeat(300).as_str())]),
                ),
                (key(TypeId::STR, OBJECT, 0x82), strings(&[(11, "Vain suomi")])),
                (key(TypeId::TXTR, OBJECT, 0x90), texture(64, 32, 8, 3)),
                (key(TypeId::TXTR, OBJECT, 0x91), b"not a texture".to_vec()),
                (key(TypeId::BCON, OBJECT, 0x100), b"anything".to_vec()),
            ],
        );
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index.update(&[found(&pack, "Base", 0)]).unwrap();
        let derived = index.derive(&[11]).unwrap();
        assert_eq!(derived.facets, 5, "every parsed facet content is counted");

        let tree = index.facets(TypeId::BHAV).unwrap().unwrap();
        assert_eq!(tree.rows.len(), 1);
        assert_eq!(value(&tree, "args", 0x1000), Some(FacetValue::Number(2)));
        assert_eq!(value(&tree, "locals", 0x1000), Some(FacetValue::Number(3)));
        assert_eq!(value(&tree, "nodes", 0x1000), Some(FacetValue::Number(2)));
        assert_eq!(value(&tree, "callers", 0x1000), Some(FacetValue::Number(0)));

        let objects = index.facets(TypeId::OBJD).unwrap().unwrap();
        assert_eq!(
            value(&objects, "catalog_name", 0x41A7),
            Some(FacetValue::Text("Chair".into()))
        );
        assert_eq!(value(&objects, "price", 0x41A7), Some(FacetValue::Number(250)));
        assert_eq!(value(&objects, "kind", 0x41A7), Some(FacetValue::Text("normal".into())));
        assert_eq!(value(&objects, "catalog_name", 0x41A8), None);
        assert_eq!(value(&objects, "kind", 0x41A8), Some(FacetValue::Text("0x4D".into())));

        let ctss = index.facets(TypeId::CTSS).unwrap().unwrap();
        assert_eq!(value(&ctss, "entries", 0x80), Some(FacetValue::Number(2)));
        assert_eq!(value(&ctss, "first", 0x80), Some(FacetValue::Text("Chair".into())));
        let long = index.facets(TypeId::STR).unwrap().unwrap();
        assert_eq!(
            value(&long, "first", 0x81),
            Some(FacetValue::Text("x".repeat(120))),
            "cut to 120 characters"
        );
        assert_eq!(value(&long, "entries", 0x82), Some(FacetValue::Number(0)));
        assert_eq!(value(&long, "first", 0x82), None, "no US English strings");

        let textures = index.facets(TypeId::TXTR).unwrap().unwrap();
        assert_eq!(value(&textures, "format", 0x90), Some(FacetValue::Text("DXT5".into())));
        assert_eq!(value(&textures, "size", 0x90), Some(FacetValue::Size(64, 32)));
        assert_eq!(value(&textures, "mips", 0x90), Some(FacetValue::Number(3)));
        assert_eq!(
            value(&textures, "format", 0x91),
            None,
            "an unreadable texture has no values"
        );

        assert!(index.facets(TypeId::BCON).unwrap().is_none());
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A user copy's facets replace the game copy's of its key.
    #[test]
    fn user_copies_replace_the_game_copies_facets() {
        let dir = scratch("facets-user");
        let (base, fix) = (dir.join("game/base.package"), dir.join("user/fix.package"));
        package(
            &base,
            &[
                (key(TypeId::BHAV, OBJECT, 0x1000), tree(0x1000, "Old")),
                (key(TypeId::BHAV, OBJECT, 0x1001), tree(0x1001, "Kept")),
                (key(TypeId::OBJD, OBJECT, 1), object("Chair", 4, 100, 0, 0)),
            ],
        );
        package(
            &fix,
            &[
                (
                    key(TypeId::BHAV, OBJECT, 0x1000),
                    body_tree(0x1000, "    args 1", "    temp[0] = 1 -> true"),
                ),
                (key(TypeId::OBJD, OBJECT, 1), object("Chair", 4, 900, 0, 0)),
            ],
        );
        let game_db = dir.join("game.db");
        let mut game = Index::open_writer(&game_db).unwrap();
        game.update(&[found(&base, "Base", 0)]).unwrap();
        game.derive(&[]).unwrap();
        drop(game);
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[live(&fix, crate::scan::USER_PACK, 0)]).unwrap();
        user.derive(&[]).unwrap();

        let trees = user.facets(TypeId::BHAV).unwrap().unwrap();
        assert_eq!(trees.rows.len(), 2);
        assert_eq!(value(&trees, "args", 0x1000), Some(FacetValue::Number(1)));
        assert_eq!(value(&trees, "args", 0x1001), Some(FacetValue::Number(0)));
        let objects = user.facets(TypeId::OBJD).unwrap().unwrap();
        assert_eq!(objects.rows.len(), 1);
        assert_eq!(value(&objects, "price", 1), Some(FacetValue::Number(900)));
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The callers column is the number of distinct resources `references_to` lists, for private,
    /// semi-global and global trees, with an override that drops a call.
    #[test]
    fn callers_match_references_to() {
        let dir = scratch("facets-callers");
        let semiglobal = group_hash(b"Test Globals");
        let (base, fix) = (dir.join("game/base.package"), dir.join("user/fix.package"));
        let calls = |calls: &[(&str, u32)]| -> String {
            let lines: Vec<String> = calls
                .iter()
                .map(|(scope, instance)| format!("    call {scope} 0x{instance:04X} ()"))
                .collect();
            format!(
                "{} -> true",
                lines.join(
                    "
"
                )
            )
        };
        package(
            &base,
            &[
                (key(TypeId::GLOB, OBJECT, 0x80), glob("Test Globals")),
                (key(TypeId::OBJD, OBJECT, 0x41A7), object("Thing", 4, 0, 0, 0x100)),
                (key(TypeId::TTAB, OBJECT, 0x100), ttab(&[0x1000, 0x1002])),
                // The object's main tree: the same private tree twice, a semi-global and a
                // global call.
                (
                    key(TypeId::BHAV, OBJECT, 0x1000),
                    body_tree(
                        0x1000,
                        "",
                        &calls(&[
                            ("private", 0x1001),
                            ("private", 0x1001),
                            ("semiglobal", 0x2000),
                            ("global", 0x0105),
                        ]),
                    ),
                ),
                (key(TypeId::BHAV, OBJECT, 0x1001), tree(0x1001, "Private")),
                (key(TypeId::BHAV, OBJECT, 0x1002), tree(0x1002, "Action")),
                // Another object in the same library.
                (key(TypeId::GLOB, OTHER, 0x80), glob("Test Globals")),
                (
                    key(TypeId::BHAV, OTHER, 0x1000),
                    body_tree(0x1000, "", &calls(&[("private", 0x1001), ("semiglobal", 0x2000)])),
                ),
                (key(TypeId::BHAV, OTHER, 0x1001), tree(0x1001, "Private")),
                (
                    key(TypeId::BHAV, semiglobal, 0x2000),
                    body_tree(0x2000, "", &calls(&[("private", 0x1001), ("global", 0x0105)])),
                ),
                (
                    key(TypeId::BHAV, semiglobal, 0x2001),
                    body_tree(0x2001, "", &calls(&[("semiglobal", 0x2000)])),
                ),
                (
                    key(TypeId::BHAV, GLOBAL, 0x0105),
                    body_tree(0x0105, "", &calls(&[("global", 0x0106)])),
                ),
                (key(TypeId::BHAV, GLOBAL, 0x0106), tree(0x0106, "Global")),
            ],
        );
        // A mod's copy of the object's main tree calls nothing.
        package(&fix, &[(key(TypeId::BHAV, OBJECT, 0x1000), tree(0x1000, "Fixed"))]);
        let game_db = dir.join("game.db");
        let mut game = Index::open_writer(&game_db).unwrap();
        game.update(&[found(&base, "Base", 0)]).unwrap();
        game.derive(&[]).unwrap();
        drop(game);
        let game = Index::open(&game_db).unwrap();
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[live(&fix, crate::scan::USER_PACK, 0)]).unwrap();
        user.derive(&[]).unwrap();

        for index in [&game, &user] {
            let facets = index.facets(TypeId::BHAV).unwrap().unwrap();
            let callers = facets.columns.iter().position(|c| c.id == "callers").unwrap();
            assert!(facets.rows.len() >= 9);
            let mut nonzero = 0;
            for row in &facets.rows {
                let key = crate::xref::key_from(TypeId::BHAV, row.scope, row.instance, row.resource, None);
                let mut referrers: Vec<String> = index
                    .references_to(&key)
                    .unwrap()
                    .iter()
                    .map(|r| r.key.to_string())
                    .collect();
                referrers.sort();
                referrers.dedup();
                assert_eq!(
                    row.values[callers],
                    Some(FacetValue::Number(referrers.len() as i64)),
                    "{key}: {referrers:?}"
                );
                nonzero += usize::from(!referrers.is_empty());
            }
            assert!(nonzero >= 5, "the fixture has callers to count");
        }
        // Without the mod the private tree is called by the object's main tree once, the
        // semi-global tree by two objects' trees and its sibling.
        let games = game.facets(TypeId::BHAV).unwrap().unwrap();
        assert_eq!(value(&games, "callers", 0x2000), Some(FacetValue::Number(3)));
        let users = user.facets(TypeId::BHAV).unwrap().unwrap();
        assert_eq!(value(&users, "callers", 0x2000), Some(FacetValue::Number(2)));
        drop((game, user));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Facets of the real game index, timed. `PLUMB_GAME_INDEX` names a game index to read.
    #[test]
    #[ignore = "needs a game index: PLUMB_GAME_INDEX"]
    fn real_game_index_timings() {
        let Some(path) = std::env::var_os("PLUMB_GAME_INDEX") else {
            panic!("PLUMB_GAME_INDEX is not set");
        };
        let index = Index::open(Path::new(&path)).unwrap();
        for type_id in [
            TypeId::BHAV,
            TypeId::OBJD,
            TypeId::STR,
            TypeId::CTSS,
            TypeId::TTAS,
            TypeId::TXTR,
        ] {
            let start = std::time::Instant::now();
            let facets = index.facets(type_id).unwrap().unwrap();
            println!(
                "{}: {} rows in {:.0} ms",
                type_id.name(),
                facets.rows.len(),
                start.elapsed().as_secs_f64() * 1000.0
            );
            if type_id == TypeId::BHAV {
                let callers = facets.columns.iter().position(|c| c.id == "callers").unwrap();
                let counts: Vec<i64> = facets
                    .rows
                    .iter()
                    .filter_map(|r| match r.values[callers] {
                        Some(FacetValue::Number(n)) => Some(n),
                        _ => None,
                    })
                    .collect();
                println!(
                    "  callers: {} trees with some, the most {}",
                    counts.iter().filter(|&&n| n > 0).count(),
                    counts.iter().max().unwrap()
                );
            }
        }
    }
}
