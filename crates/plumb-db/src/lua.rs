//! Lua scripts in the index: which script a name is, what runs it and what it uses.
//!
//! Only the newest pack's `ObjectScripts.package` loads, so a script is found by name among the
//! game layer's live winners alone (a mod's copy of one never runs), the later entry of the
//! package winning a name like the game's script manager has it. An OLUA is a global named by
//! its script name and a GLUA defines whatever globals it assigns, so a script uses another when
//! it reads a global the other writes (or the other's name, for an OLUA). A SimAntics tree runs
//! an OLUA through primitive 0x7E, which reads the script's name from an entry of a STR#.

use std::collections::{BTreeMap, HashSet};

use anyhow::Result;
use plumb_core::TypeId;
use rusqlite::{OptionalExtension, params};

use crate::derive::BY_NAME;
use crate::index::Index;
use crate::query::{KeyQuery, Layer};
use crate::xref::{Groups, Incoming, Outgoing, key_from};

/// Whether `type_id` is a Lua script type.
pub fn is_script(type_id: TypeId) -> bool {
    type_id == TypeId::OLUA || type_id == TypeId::GLUA
}

/// What a script's function touches, as stored: function, kind, name, argument.
type Fact = (u32, String, String, Option<u32>);

/// The head of a path: the global it starts at.
fn head(path: &str) -> &str {
    path.split(['.', ':']).next().unwrap_or(path)
}

impl Index {
    /// The schema of the game layer: `game` when the user index is on top of it.
    fn game_schema(&self) -> &'static str {
        if self.game { "game" } else { "main" }
    }

    /// The script a Lua global of this name runs: the winning OLUA or GLUA of the game layer with
    /// the name, or none. The user layer is never consulted.
    pub fn lua_script(&self, name: &str) -> Result<Option<KeyQuery>> {
        let schema = self.game_schema();
        let key = self
            .conn
            .prepare_cached(&format!(
                "SELECT w.type, w.scope, w.instance, w.resource, l.stem
                 FROM {schema}.live_winner w CROSS JOIN {schema}.name n ON n.hash = w.hash
                 JOIN {schema}.package p ON p.id = w.package
                 LEFT JOIN {schema}.local_group l ON l.scope = w.scope
                 WHERE w.type IN (?1, ?2) AND n.kind = 'lua' AND n.name = ?3
                 ORDER BY p.position DESC, w.idx DESC LIMIT 1"
            ))?
            .query_row(params![TypeId::OLUA.0, TypeId::GLUA.0, name], |r| {
                Ok(key_from(TypeId(r.get(0)?), r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?;
        Ok(key)
    }

    /// The scripts of the game layer that assign the global `name`, and the OLUA named `name`.
    fn lua_definers(&self, name: &str) -> Result<Vec<KeyQuery>> {
        let schema = self.game_schema();
        let mut out: Vec<KeyQuery> = self
            .conn
            .prepare_cached(&format!(
                "SELECT w.type, w.scope, w.instance, w.resource, l.stem
                 FROM {schema}.lua_fact f CROSS JOIN {schema}.live_winner w ON w.hash = f.hash
                 LEFT JOIN {schema}.local_group l ON l.scope = w.scope
                 WHERE f.kind = 'global_write' AND f.name = ?1 AND w.type IN (?2, ?3)
                 GROUP BY w.type, w.scope, w.instance, w.resource ORDER BY w.idx"
            ))?
            .query_map(params![name, TypeId::OLUA.0, TypeId::GLUA.0], |r| {
                Ok(key_from(TypeId(r.get(0)?), r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        if let Some(script) = self.lua_script(name)?
            && script.type_id == TypeId::OLUA
            && !out.contains(&script)
        {
            out.push(script);
        }
        Ok(out)
    }

    fn lua_facts_of(&self, schema: &str, hash: &[u8; 16]) -> Result<Vec<Fact>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT func, kind, name, arg FROM {schema}.lua_fact WHERE hash = ?1 ORDER BY func, rowid"
        ))?;
        let rows = stmt.query_map([hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What the winning copy of the script `key` uses: the scripts defining the globals it
    /// reads, the engine functions it calls and the SimAntics slots it addresses.
    pub(crate) fn lua_references_from(&self, key: &KeyQuery) -> Result<Vec<Outgoing>> {
        let Some(w) = self.winner_of(key)? else {
            return Ok(Vec::new());
        };
        let facts = self.lua_facts_of(w.schema, &w.hash)?;
        let own = self.lua_names_defined(w.schema, &w.hash, key.type_id, &facts)?;
        let outgoing = |site, via: &str, type_id, targets, symbol, sub| Outgoing {
            site,
            via: via.to_owned(),
            type_id,
            scope: BY_NAME,
            instance: 0,
            sub,
            targets,
            depends_on_object: false,
            symbol: Some(symbol),
        };
        let mut reads: BTreeMap<&str, u32> = BTreeMap::new();
        for (func, kind, name, _) in &facts {
            if kind == "global_read" && !own.contains(name) {
                reads.entry(name).or_insert(*func);
            }
        }
        let mut out = Vec::new();
        let mut defined = HashSet::new();
        for (name, func) in reads {
            let targets: Vec<KeyQuery> = self.lua_definers(name)?.into_iter().filter(|t| t != key).collect();
            if let Some(first) = targets.first() {
                defined.insert(name);
                out.push(outgoing(func, "global", first.type_id, targets, name.to_owned(), None));
            }
        }
        let mut called = HashSet::new();
        for (func, kind, name, _) in &facts {
            let h = head(name);
            if kind == "call" && !defined.contains(h) && !own.contains(h) && called.insert(name) {
                out.push(outgoing(*func, "call", TypeId::GLUA, Vec::new(), name.clone(), None));
            }
        }
        for (func, kind, name, arg) in &facts {
            if kind == "slot" {
                out.push(outgoing(*func, "slot", TypeId::GLUA, Vec::new(), name.clone(), *arg));
            }
        }
        Ok(out)
    }

    /// The globals a script defines: what it assigns, and for an OLUA its name.
    fn lua_names_defined(
        &self,
        schema: &str,
        hash: &[u8; 16],
        type_id: TypeId,
        facts: &[Fact],
    ) -> Result<HashSet<String>> {
        let mut out: HashSet<String> = facts
            .iter()
            .filter(|(_, kind, _, _)| kind == "global_write")
            .map(|(_, _, name, _)| name.clone())
            .collect();
        if type_id == TypeId::OLUA {
            out.extend(
                self.names_of(schema, hash)?
                    .into_iter()
                    .filter(|(kind, _)| kind == "lua")
                    .map(|(_, name)| name),
            );
        }
        Ok(out)
    }

    /// The script a Lua reference of a tree names, for a reference to the STR# entry `target`
    /// at `index`: the entry's string, and for inline source the global it runs under, which
    /// carries the `group` the reference resolved to.
    pub(crate) fn lua_ref_outgoing(&self, o: &mut Outgoing, group: Option<i64>) -> Result<Option<Outgoing>> {
        let (Some(target), Some(index)) = (o.targets.first(), o.sub) else {
            return Ok(None);
        };
        let Some(w) = self.winner_of(target)? else {
            return Ok(None);
        };
        let name: Option<String> = self
            .conn
            .prepare_cached(&format!(
                "SELECT name FROM {}.lua_entry WHERE hash = ?1 AND idx = ?2",
                w.schema
            ))?
            .query_row(params![w.hash, index], |r| r.get(0))
            .optional()?;
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            return Ok(None);
        };
        if o.via == "lua inline" {
            o.symbol = group.map(|g| format!("{name}_0x{g:X}"));
            return Ok(None);
        }
        o.symbol = Some(name.clone());
        let script = self.lua_script(&name)?;
        Ok(Some(Outgoing {
            site: o.site,
            via: "script".to_owned(),
            type_id: script.as_ref().map_or(TypeId::OLUA, |s| s.type_id),
            scope: BY_NAME,
            instance: 0,
            sub: None,
            targets: script.into_iter().collect(),
            depends_on_object: false,
            symbol: Some(name),
        }))
    }

    /// What uses the script `key`: the scripts of the game layer reading a global it defines,
    /// and for an OLUA the trees whose Lua primitives name it.
    pub(crate) fn lua_references_to(&self, key: &KeyQuery, groups: &Groups) -> Result<Vec<Incoming>> {
        let Some(w) = self.winner_of(key)? else {
            return Ok(Vec::new());
        };
        let facts = self.lua_facts_of(w.schema, &w.hash)?;
        let defined = self.lua_names_defined(w.schema, &w.hash, key.type_id, &facts)?;
        let mut names: Vec<&String> = defined.iter().collect();
        names.sort();
        let schema = self.game_schema();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for name in names {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT w.type, w.scope, w.instance, w.resource, l.stem, MIN(f.func), p.path, p.pack, p.rel,
                        (SELECT n.name FROM {schema}.name n WHERE n.hash = w.hash ORDER BY n.id LIMIT 1)
                 FROM {schema}.lua_fact f CROSS JOIN {schema}.live_winner w ON w.hash = f.hash
                 JOIN {schema}.package p ON p.id = w.package
                 LEFT JOIN {schema}.local_group l ON l.scope = w.scope
                 WHERE f.kind = 'global_read' AND f.name = ?1 AND w.type IN (?2, ?3)
                 GROUP BY w.type, w.scope, w.instance, w.resource ORDER BY w.idx"
            ))?;
            let mut rows = stmt.query(params![name, TypeId::OLUA.0, TypeId::GLUA.0])?;
            while let Some(r) = rows.next()? {
                let reader = key_from(TypeId(r.get(0)?), r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
                if &reader == key || !seen.insert((reader.to_string(), name.clone())) {
                    continue;
                }
                out.push(Incoming {
                    key: reader,
                    layer: Layer::Game,
                    package: r.get(6)?,
                    pack: r.get(7)?,
                    rel: r.get(8)?,
                    site: r.get(5)?,
                    via: "global".to_owned(),
                    sub: None,
                    name: r.get(9)?,
                    symbol: Some(name.clone()),
                });
            }
        }
        if key.type_id == TypeId::OLUA {
            for name in self
                .names_of(w.schema, &w.hash)?
                .into_iter()
                .filter(|(k, _)| k == "lua")
            {
                out.extend(self.lua_runners(&name.1, groups)?);
            }
        }
        Ok(out)
    }

    /// The trees running the objLua script `name`: those with a Lua reference to a STR# entry
    /// that holds the name.
    fn lua_runners(&self, name: &str, groups: &Groups) -> Result<Vec<Incoming>> {
        // The entries of each STR# that hold the name.
        let mut tables: Vec<(KeyQuery, Vec<u32>)> = Vec::new();
        for &(schema, _) in self.schemas() {
            // A game table loses to a user copy of its key.
            let upper = match (schema, self.game) {
                ("game", true) => format!(" AND {}", crate::live::not_overridden("w")),
                _ => String::new(),
            };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT w.scope, w.instance, w.resource, l.stem, e.idx
                 FROM {schema}.lua_entry e CROSS JOIN {schema}.live_winner w ON w.hash = e.hash
                 LEFT JOIN {schema}.local_group l ON l.scope = w.scope
                 WHERE e.name = ?1 AND w.type = ?2{upper} ORDER BY w.scope, w.instance, e.idx"
            ))?;
            let rows = stmt.query_map(params![name, TypeId::STR.0], |r| {
                Ok((
                    key_from(TypeId::STR, r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?),
                    r.get::<_, u32>(4)?,
                ))
            })?;
            for row in rows {
                let (table, index) = row?;
                match tables.iter_mut().find(|(t, _)| *t == table) {
                    Some((_, entries)) => entries.push(index),
                    None => tables.push((table, vec![index])),
                }
            }
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (table, entries) in tables {
            for r in self.references_to_in(&table, groups)? {
                if r.via == "lua"
                    && r.sub.is_some_and(|i| entries.contains(&i))
                    && seen.insert((r.key.to_string(), r.site))
                {
                    out.push(r);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use lua50::{Constant, Instruction, OpCode};
    use plumb_core::TypeId;
    use plumb_resources::Olua;
    use plumb_resources::StrTable;
    use plumb_resources::str::{StrEntry, StrFormat};

    use super::*;
    use crate::scan;
    use crate::testing::{live, package, scratch};

    const OBJECT: u32 = 0x7F00_0001;
    const OTHER: u32 = 0x7F00_0002;
    const LOCAL: u32 = 0xFFFF_FFFF;

    fn script(name: &str, constants: Vec<Constant>, code: Vec<Instruction>) -> Vec<u8> {
        let chunk = lua50::Chunk {
            main: lua50::Proto {
                source: Some("=(none)".into()),
                line_defined: 0,
                num_upvalues: 0,
                num_params: 0,
                is_vararg: false,
                max_stack: 6,
                line_info: vec![],
                loc_vars: vec![],
                upvalue_names: vec![],
                constants,
                protos: vec![],
                code,
            },
        };
        Olua {
            version: 0,
            name: name.as_bytes().to_vec(),
            chunk: chunk.write(),
        }
        .to_bytes()
    }

    fn k(s: &str) -> Constant {
        Constant::Str(s.into())
    }

    /// `Tuning = {}`.
    fn tuning() -> Vec<u8> {
        script(
            "Tuning",
            vec![k("Tuning")],
            vec![
                Instruction::abc(OpCode::NewTable, 0, 0, 0),
                Instruction::abx(OpCode::SetGlobal, 0, 0),
                Instruction::abc(OpCode::Return, 0, 1, 0),
            ],
        )
    }

    /// `return Tuning.rate + GetTemp(3)`.
    fn lot_value(name: &str) -> Vec<u8> {
        script(
            name,
            vec![k("Tuning"), k("rate"), k("GetTemp"), Constant::Number(3.0)],
            vec![
                Instruction::abx(OpCode::GetGlobal, 0, 0),
                Instruction::abc(OpCode::GetTable, 0, 0, 250 + 1),
                Instruction::abx(OpCode::GetGlobal, 1, 2),
                Instruction::abx(OpCode::LoadK, 2, 3),
                Instruction::abc(OpCode::Call, 1, 2, 2),
                Instruction::abc(OpCode::Add, 0, 0, 1),
                Instruction::abc(OpCode::Return, 0, 2, 0),
            ],
        )
    }

    /// A STR# of (name, inline source) entries.
    fn lua_table(entries: &[(&str, &str)]) -> Vec<u8> {
        StrTable {
            filename: [0; 64],
            format: StrFormat::LanguageCoded,
            entries: entries
                .iter()
                .map(|&(name, source)| StrEntry {
                    language: 1,
                    value: name.as_bytes().to_vec(),
                    description: source.as_bytes().to_vec(),
                })
                .collect(),
            trailing: Vec::new(),
        }
        .to_bytes()
    }

    fn tree(instance: u32, node: &str) -> Vec<u8> {
        let src = format!("bhav 0x{instance:04X} \"Tree {instance:X}\" {{\n    {node} -> true\n}}");
        simantics_asm::assemble(&src).unwrap().remove(0).bhav.to_bytes()
    }

    fn key(s: &str) -> KeyQuery {
        s.parse().unwrap()
    }

    fn keys(incoming: &[Incoming]) -> Vec<String> {
        incoming.iter().map(|r| r.key.to_string()).collect()
    }

    fn via(r: &Outgoing) -> (&str, Option<&str>) {
        (r.via.as_str(), r.symbol.as_deref())
    }

    #[test]
    fn scripts_are_found_by_name_and_cross_referenced() {
        let dir = scratch("lua");
        let res = |type_id, group, instance| plumb_core::ResourceKey::new(type_id, group, instance, 0);
        let game = dir.join("game/objectscripts.package");
        package(
            &game,
            &[
                (res(TypeId::GLUA, LOCAL, 0xFF00_0001), tuning()),
                (res(TypeId::OLUA, LOCAL, 0xFF00_0002), lot_value("LotValue")),
            ],
        );
        let objects = dir.join("game/objects.package");
        package(
            &objects,
            &[
                (
                    res(TypeId::STR, OBJECT, 0x130),
                    lua_table(&[("LotValue", ""), ("Inline", "x = 1")]),
                ),
                (
                    res(TypeId::BHAV, OBJECT, 0x1000),
                    tree(0x1000, "lua(script: 0, table: 0x130, in_objlua, private_strings)"),
                ),
                (
                    res(TypeId::BHAV, OBJECT, 0x1001),
                    tree(0x1001, "lua(script: 1, table: 0x130, private_strings)"),
                ),
                (res(TypeId::STR, OTHER, 0x130), lua_table(&[("Inline", "y = 2")])),
                (
                    res(TypeId::BHAV, OTHER, 0x1000),
                    tree(0x1000, "lua(script: 0, table: 0x130, private_strings)"),
                ),
            ],
        );
        // A mod's script of the same name never loads.
        let modded = dir.join("user/mod.package");
        package(
            &modded,
            &[(res(TypeId::OLUA, LOCAL, 0xFF00_0002), lot_value("LotValue"))],
        );

        let game_db = dir.join("game.db");
        let mut index = Index::open_writer(&game_db).unwrap();
        index
            .update(&[live(&game, "Base", 0), live(&objects, "Base", 1)])
            .unwrap();
        let derived = index.derive(&[]).unwrap();
        assert_eq!(derived.lua_entries, 3, "the entries of both tables");

        let tuning_key = key("GLUA/local:objectscripts/FF000001");
        let lot_key = key("OLUA/local:objectscripts/FF000002");
        assert_eq!(index.lua_script("Tuning").unwrap(), Some(tuning_key.clone()));
        assert_eq!(index.lua_script("LotValue").unwrap(), Some(lot_key.clone()));
        assert_eq!(index.lua_script("Nothing").unwrap(), None);
        let groups = index.groups().unwrap();

        // A script uses the scripts defining the globals it reads, and says what else it calls.
        let from = index.references_from_in(&lot_key, &groups).unwrap();
        assert_eq!(
            from.iter().map(via).collect::<Vec<_>>(),
            [
                ("global", Some("Tuning")),
                ("call", Some("GetTemp")),
                ("slot", Some("GetTemp"))
            ]
        );
        assert_eq!(from[0].targets, std::slice::from_ref(&tuning_key));
        assert_eq!(from[2].sub, Some(3));
        let to_tuning = index.references_to_in(&tuning_key, &groups).unwrap();
        assert_eq!(keys(&to_tuning), [lot_key.to_string()]);
        assert_eq!(
            (to_tuning[0].via.as_str(), to_tuning[0].symbol.as_deref()),
            ("global", Some("Tuning"))
        );
        assert_eq!(to_tuning[0].name.as_deref(), Some("LotValue"));

        // A tree running an objLua script: the STR# entry, then the script.
        let runner = key("BHAV/7F000001/1000");
        let from = index.references_from_in(&runner, &groups).unwrap();
        assert_eq!(
            from.iter().map(via).collect::<Vec<_>>(),
            [("lua", Some("LotValue")), ("script", Some("LotValue"))]
        );
        assert_eq!(from[0].targets, [key("STR#/7F000001/130")]);
        assert_eq!(from[1].targets, std::slice::from_ref(&lot_key));
        // And the script knows its runner; the trees with inline source run no script.
        let to_lot = index.references_to_in(&lot_key, &groups).unwrap();
        assert_eq!(keys(&to_lot), [runner.to_string()]);
        assert_eq!(to_lot[0].via, "lua");

        // Inline source runs under the entry's string and the group.
        let from = index.references_from_in(&key("BHAV/7F000001/1001"), &groups).unwrap();
        assert_eq!(
            from.iter().map(via).collect::<Vec<_>>(),
            [("lua inline", Some("Inline_0x7F000001"))]
        );
        let from = index.references_from_in(&key("BHAV/7F000002/1000"), &groups).unwrap();
        assert_eq!(
            from.iter().map(via).collect::<Vec<_>>(),
            [("lua inline", Some("Inline_0x7F000002"))]
        );
        let table = index.references_to_in(&key("STR#/7F000001/130"), &groups).unwrap();
        assert_eq!(
            table.iter().map(|r| r.via.as_str()).collect::<Vec<_>>(),
            ["lua", "lua inline"]
        );
        drop(index);

        // The user layer never takes part.
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&game_db).unwrap();
        user.update(&[live(&modded, scan::USER_PACK, 0)]).unwrap();
        user.derive(&[]).unwrap();
        assert_eq!(user.lua_script("LotValue").unwrap(), Some(lot_key.clone()));
        let groups = user.groups().unwrap();
        assert_eq!(
            keys(&user.references_to_in(&tuning_key, &groups).unwrap()),
            [lot_key.to_string()]
        );
        let mod_key = key("OLUA/local:mod/FF000002");
        assert_eq!(
            user.references_from_in(&mod_key, &groups).unwrap()[0].targets,
            [tuning_key]
        );
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
