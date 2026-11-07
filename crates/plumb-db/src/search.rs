//! Search over loaded resources: names (trees, objects, constant tables, semi-global libraries)
//! by substring, and strings by words, in US English and one other language. Only winning copies are found.

use std::collections::HashSet;

use anyhow::Result;
use plumb_core::TypeId;
use rusqlite::types::Value;

use crate::index::Index;
use crate::query::{KeyQuery, Layer};

#[derive(Debug, Clone)]
pub struct Hit {
    pub key: KeyQuery,
    /// `tree`, `object`, `constants`, `semiglobal` or `string`.
    pub kind: String,
    /// The name, or the string found.
    pub text: String,
    /// The string's index in its table.
    pub index: Option<u32>,
    /// The string's language.
    pub language: Option<u8>,
    pub layer: Layer,
    pub pack: String,
    pub rel: String,
}

/// `text` as one FTS5 phrase, matching its last word as a prefix.
fn phrase(text: &str) -> String {
    format!("\"{}\"*", text.replace('"', "\"\""))
}

impl Index {
    /// Loaded resources whose name contains `text`, then strings containing its words, at most
    /// `limit` of each.
    /// Strings match in US English and `language`, if it is indexed.
    pub fn search(&self, text: &str, limit: usize, language: u8) -> Result<Vec<Hit>> {
        self.search_kind(text, None, limit, language)
    }

    /// [`Index::search`] for hits of one kind only (`tree`, `object`, `constants`, `semiglobal`
    /// or `string`), at most `limit` of them; every kind without one. Fewer than `limit` of a
    /// kind means there are no more.
    pub fn search_kind(&self, text: &str, kind: Option<&str>, limit: usize, language: u8) -> Result<Vec<Hit>> {
        let mut out = Vec::new();
        if kind != Some("string") {
            out.extend(self.hits(text, kind, language, limit)?);
        }
        if kind.is_none_or(|k| k == "string") {
            out.extend(self.hits(text, Some("string"), language, limit)?);
        }
        Ok(out)
    }

    /// A page of the hits of one kind: at most `limit` from `offset` on, in the order
    /// [`Index::search_kind`] gives them, and whether more follow.
    pub fn search_page(
        &self,
        text: &str,
        kind: &str,
        offset: usize,
        limit: usize,
        language: u8,
    ) -> Result<(Vec<Hit>, bool)> {
        let mut hits = self.hits(text, Some(kind), language, offset + limit + 1)?;
        let more = hits.len() > offset + limit;
        hits.truncate(offset + limit);
        Ok((hits.into_iter().skip(offset).collect(), more))
    }

    /// The first `count` hits of `kind` (`string`, a kind of name, or any name if `None`): user
    /// content's, then the game's, each in the order its search table holds them. Only winning
    /// copies are matched, so every hit counts.
    fn hits(&self, text: &str, kind: Option<&str>, language: u8, count: usize) -> Result<Vec<Hit>> {
        let text = text.trim();
        let mut out = Vec::new();
        if text.is_empty() || count == 0 {
            return Ok(out);
        }
        let strings = kind == Some("string");
        // Trigram matching needs three characters; shorter names are matched by scanning.
        let trigram = text.chars().count() >= 3;
        let (pattern, second) = match (strings, trigram) {
            (true, _) => (phrase(text), Value::Integer(i64::from(language))),
            (false, true) => (phrase(text), kind.map_or(Value::Null, |k| Value::Text(k.to_owned()))),
            (false, false) => (text.to_owned(), kind.map_or(Value::Null, |k| Value::Text(k.to_owned()))),
        };
        // A string in two languages matches once, in the first.
        let mut seen = HashSet::new();
        for &(schema, layer) in self.schemas() {
            let (found, from, filter, order) = match (strings, trigram) {
                (true, _) => (
                    "'string', string_search.text, string_search.idx, string_search.lang",
                    format!("{schema}.string_search JOIN {schema}.live_winner w ON w.hash = string_search.hash"),
                    "string_search MATCH ?1 AND string_search.lang IN (1, ?2)",
                    "string_search.rowid",
                ),
                (false, true) => (
                    "n.kind, n.name, NULL, NULL",
                    format!(
                        "{schema}.name_search JOIN {schema}.name n ON n.id = name_search.rowid
                         JOIN {schema}.live_winner w ON w.hash = n.hash"
                    ),
                    "name_search MATCH ?1 AND (?2 IS NULL OR n.kind = ?2)",
                    "name_search.rowid",
                ),
                (false, false) => (
                    "n.kind, n.name, NULL, NULL",
                    format!("{schema}.name n JOIN {schema}.live_winner w ON w.hash = n.hash"),
                    "n.name LIKE '%' || ?1 || '%' AND (?2 IS NULL OR n.kind = ?2)",
                    "n.id",
                ),
            };
            // A game copy loses to a user copy of its key.
            let upper = if schema == "game" {
                format!(" AND {}", crate::live::not_overridden("w"))
            } else {
                String::new()
            };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT w.type, w.scope, w.instance, w.resource, p.pack, p.rel, {found}, l.stem
                 FROM {from}
                 JOIN {schema}.package p ON p.id = w.package
                 LEFT JOIN {schema}.local_group l ON l.scope = w.scope
                 WHERE {filter}{upper}
                 ORDER BY {order}"
            ))?;
            let mut rows = stmt.query(rusqlite::params![pattern, second])?;
            while out.len() < count
                && let Some(r) = rows.next()?
            {
                let (type_id, scope, instance, resource): (u32, i64, u32, u32) =
                    (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                let index: Option<u32> = r.get(8)?;
                if !seen.insert((type_id, scope, instance, resource, index)) {
                    continue;
                }
                out.push(Hit {
                    key: crate::xref::key_from(TypeId(type_id), scope, instance, resource, r.get(10)?),
                    kind: r.get(6)?,
                    text: r.get(7)?,
                    index,
                    language: r.get(9)?,
                    layer,
                    pack: r.get(4)?,
                    rel: r.get(5)?,
                });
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
    use plumb_resources::StrTable;
    use plumb_resources::str::{StrEntry, StrFormat};

    use super::*;
    use crate::scan::{Found, Role};

    const GROUP: u32 = 0x7F00_0001;

    /// A live package at `path` holding a tree named `name` and a string table saying `text`.
    fn package(path: &Path, position: usize, tree: u32, name: &str, strings: u32, text: &str) -> Found {
        let src = format!("bhav 0x{tree:04X} \"{name}\" {{\n    temp[0] = 1 -> true\n}}");
        let bhav = simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes();
        let table = StrTable {
            filename: [0; 64],
            format: StrFormat::LanguageCoded,
            entries: vec![StrEntry {
                language: 1,
                value: text.as_bytes().to_vec(),
                description: Vec::new(),
            }],
            trailing: Vec::new(),
        };
        let mut writer = PackageWriter::new(IndexFormat::Long);
        let resources = [
            (ResourceKey::new(TypeId::BHAV, GROUP, tree, 0), bhav),
            (ResourceKey::new(TypeId::STR, GROUP, strings, 0), table.to_bytes()),
        ];
        for (key, data) in &resources {
            writer.add(*key, data, Compression::None).unwrap();
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, writer.write().unwrap()).unwrap();
        Found {
            path: path.to_owned(),
            pack: "Base",
            pack_order: 0,
            rel: format!("Res/Objects/{}", path.file_name().unwrap().to_string_lossy()),
            role: Role::Live,
            position: Some(position),
        }
    }

    /// Every page of the hits of `kind`, `limit` at a time, with whether each said more follow.
    fn pages(index: &Index, text: &str, kind: &str, limit: usize) -> Vec<(Vec<String>, bool)> {
        let mut out = Vec::new();
        loop {
            let (hits, more) = index.search_page(text, kind, out.len() * limit, limit, 1).unwrap();
            out.push((hits.iter().map(|h| h.key.to_string()).collect(), more));
            if !more {
                return out;
            }
        }
    }

    fn sizes(pages: Vec<(Vec<String>, bool)>) -> Vec<(usize, bool)> {
        pages.into_iter().map(|(keys, more)| (keys.len(), more)).collect()
    }

    /// Pages are full and `more` is exact, though most of the copies whose names and strings
    /// match lost to another copy of their key.
    #[test]
    fn pages_count_only_winning_copies() {
        let dir = std::env::temp_dir().join(format!("plumb-db-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Thirty copies of one tree and one string table, each overriding the one before it.
        let mut set: Vec<Found> = (0..30)
            .map(|i| {
                let path = dir.join(format!("game/copy{i}.package"));
                package(
                    &path,
                    i,
                    0x1000,
                    &format!("Apple tree {i}"),
                    0x12D,
                    &format!("apple pie {i}"),
                )
            })
            .collect();
        for j in 0..5u32 {
            let path = dir.join(format!("game/solo{j}.package"));
            set.push(package(
                &path,
                30 + j as usize,
                0x2000 + j,
                &format!("Apple solo {j}"),
                0x200 + j,
                &format!("apple tart {j}"),
            ));
        }
        let mut game = Index::open_writer(&dir.join("game.db")).unwrap();
        game.update(&set).unwrap();
        game.derive(&[]).unwrap();

        assert_eq!(sizes(pages(&game, "apple", "tree", 4)), [(4, true), (2, false)]);
        assert_eq!(
            sizes(pages(&game, "apple", "tree", 2)),
            [(2, true), (2, true), (2, false)]
        );
        assert_eq!(
            sizes(pages(&game, "ap", "tree", 3)),
            [(3, true), (3, false)],
            "short text scans"
        );
        assert_eq!(sizes(pages(&game, "apple", "string", 5)), [(5, true), (1, false)]);
        assert_eq!(sizes(pages(&game, "apple", "tree", 6)), [(6, false)]);
        let mut keys: Vec<String> = pages(&game, "apple", "tree", 4)
            .into_iter()
            .flat_map(|(k, _)| k)
            .collect();
        keys.sort();
        let mut expected = vec!["plumb:BHAV/7F000001/1000".to_owned()];
        expected.extend((0..5).map(|j| format!("plumb:BHAV/7F000001/{:X}", 0x2000 + j)));
        assert_eq!(keys, expected);
        let winner = game.search_kind("apple tree", Some("tree"), 10, 1).unwrap();
        assert_eq!(winner.len(), 1);
        assert_eq!(winner[0].text, "Apple tree 29");
        assert_eq!(game.search("apple", 4, 1).unwrap().len(), 8, "four names, four strings");
        drop(game);

        // A user copy hides the game's copy of its key.
        let fix = package(
            &dir.join("user/fix.package"),
            0,
            0x2000,
            "Apple fix",
            0x200,
            "apple crumble",
        );
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.update(&[fix]).unwrap();
        user.derive(&[]).unwrap();
        user.attach_game(&dir.join("game.db")).unwrap();
        let all = user.search_page("apple", "tree", 0, 10, 1).unwrap().0;
        assert_eq!(all.len(), 6);
        let fixed: Vec<_> = all.iter().filter(|h| h.key.instance == 0x2000).collect();
        assert_eq!(fixed.len(), 1);
        assert_eq!((fixed[0].layer, fixed[0].text.as_str()), (Layer::User, "Apple fix"));
        assert_eq!(sizes(pages(&user, "apple", "tree", 3)), [(3, true), (3, false)]);
        let strings = user.search_page("apple", "string", 0, 10, 1).unwrap().0;
        assert_eq!(strings.len(), 6);
        assert!(!strings.iter().any(|h| h.text == "apple tart 0"));
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A hit in a package's local group is named by the package's file stem, in pages of names
    /// and of strings alike.
    #[test]
    fn local_hits_are_named_by_file_stem() {
        use crate::testing::{key, live, scratch, strings, tree};
        let dir = scratch("search-local");
        let path = dir.join("Lamp.package");
        crate::testing::package(
            &path,
            &[
                (key(TypeId::BHAV, u32::MAX, 0x1000), tree(0x1000, "Lamp glow")),
                (key(TypeId::STR, 0xFFFF_FFFE, 0x12D), strings(&[(1, "A glowing lamp")])),
            ],
        );
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index.update(&[live(&path, "Base", 0)]).unwrap();
        index.derive(&[]).unwrap();
        let (trees, more) = index.search_page("glow", "tree", 0, 10, 1).unwrap();
        assert!(!more);
        assert_eq!(trees[0].key.to_string(), "plumb:BHAV/local:lamp/1000");
        let (texts, _) = index.search_page("glowing", "string", 0, 10, 1).unwrap();
        assert_eq!(texts[0].key.to_string(), "plumb:STR#/local:lamp/12D");
        assert_eq!(
            index.search_page("gl", "tree", 0, 10, 1).unwrap().0.len(),
            1,
            "short text scans"
        );
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
