//! What is derived from a resource's contents alone, stored once per distinct content:
//! references to other resources (cross-reference edges), names, object GUIDs, semi-global
//! library names, English text for search, and what Lua scripts touch. References are stored as their scope and
//! instance; [`crate::xref`] resolves them against the referring entry's group.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Instant;

use anyhow::Result;
use plumb_core::TypeId;
use plumb_resources::bin::filename_text;
use plumb_resources::str::{DEFAULT_LANGUAGE, TRANSLATED};
use plumb_resources::ttab::TtabBody;
use plumb_resources::txtr::Txtr;
use plumb_resources::{Bcon, Bhav, Glob, Objd, Objf, Olua, StrTable, Ttab, objd};
use rayon::prelude::*;
use rusqlite::{Connection, params};
use simantics_asm::Scope;
use simantics_asm::forms::str::decode;
use simantics_asm::refs::{Target, references};

use crate::index::Index;

/// Bump when what is derived changes: the derived tables are then rebuilt from the contents,
/// without reindexing packages.
pub(crate) const DERIVED_VERSION: i64 = 7;

const SCHEMA: &str = "
-- Contents examined.
CREATE TABLE derived (hash BLOB PRIMARY KEY) WITHOUT ROWID;
-- A reference from content `hash`: at `site` (a node, interaction or hook index; 0 for a
-- field), `via` what (call, const, strings, object, action, guard, hook, hook guard,
-- interactions, catalog, slots, lua, lua inline), to a resource of `type` with `instance` in `scope`
-- (0 private, 1 semi-global, 2 global, 3 the referrer's own group, 4 by GUID, instance being the GUID,
-- 5 by name); `sub` is the entry or string index read, if known.
CREATE TABLE ref (
    hash BLOB NOT NULL,
    site INTEGER NOT NULL,
    via TEXT NOT NULL,
    type INTEGER NOT NULL,
    scope INTEGER NOT NULL,
    instance INTEGER NOT NULL,
    sub INTEGER
);
CREATE INDEX ref_hash ON ref (hash);
CREATE INDEX ref_target ON ref (type, instance, scope);
-- Names: a tree's or constant table's filename (`tree`, `constants`), an object's (`object`),
-- a semi-global library's (`semiglobal`), a Lua script's (`lua`).
CREATE TABLE name (id INTEGER PRIMARY KEY, hash BLOB NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL);
CREATE INDEX name_hash ON name (hash);
CREATE VIRTUAL TABLE name_search USING fts5 (name, content = 'name', content_rowid = 'id', tokenize = 'trigram');
-- The GUID an OBJD defines.
CREATE TABLE guid (guid INTEGER NOT NULL, hash BLOB NOT NULL);
CREATE INDEX guid_guid ON guid (guid);
CREATE INDEX guid_hash ON guid (hash);
-- The semi-global library group a GLOB names.
CREATE TABLE semiglobal (hash BLOB PRIMARY KEY, grp INTEGER NOT NULL) WITHOUT ROWID;
-- An OBJD's fields, as little-endian 16-bit words, for catalog listings.
CREATE TABLE objd (hash BLOB PRIMARY KEY, fields BLOB NOT NULL) WITHOUT ROWID;
-- A CTSS table's catalog name and description (strings 0 and 1): US English, and each other
-- translated language where it differs from US English.
CREATE TABLE catalog (hash BLOB NOT NULL, lang INTEGER NOT NULL, name TEXT, description TEXT, PRIMARY KEY (hash, lang)) WITHOUT ROWID;
-- Strings of STR#, CTSS and TTAs tables in the indexed languages: US English, and the others
-- where they differ from US English. `idx` is the string's index.
CREATE VIRTUAL TABLE string_search USING fts5 (text, hash UNINDEXED, idx UNINDEXED, lang UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');
-- A tree's argument, local and node counts.
CREATE TABLE bhav_facet (hash BLOB PRIMARY KEY, args INTEGER NOT NULL, locals INTEGER NOT NULL, nodes INTEGER NOT NULL) WITHOUT ROWID;
-- A string table's US English string count and first string.
CREATE TABLE strings_facet (hash BLOB PRIMARY KEY, entries INTEGER NOT NULL, first TEXT) WITHOUT ROWID;
-- A texture's pixel format, size and mip levels of its first image.
CREATE TABLE txtr_facet (hash BLOB PRIMARY KEY, format INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, mips INTEGER NOT NULL) WITHOUT ROWID;
-- What an OLUA or GLUA's functions (`func`, numbered as in `lua50::facts`) touch: `kind` is
-- global_read, global_write, field_read, field_write, call or slot; `name` the global, field
-- path or callee; `arg` the slot number of a slot.
CREATE TABLE lua_fact (hash BLOB NOT NULL, func INTEGER NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, arg INTEGER);
CREATE INDEX lua_fact_hash ON lua_fact (hash);
CREATE INDEX lua_fact_name ON lua_fact (kind, name);
-- The entries of the STR# tables Lua primitives read: `name` is the entry's string, the name of
-- an objLua script or the label of inline source, which is in the description unless `inline` is 0.
CREATE TABLE lua_entry (hash BLOB NOT NULL, idx INTEGER NOT NULL, name TEXT NOT NULL, inline INTEGER NOT NULL, PRIMARY KEY (hash, idx)) WITHOUT ROWID;
CREATE INDEX lua_entry_name ON lua_entry (name);
-- The STR# contents whose entries are in `lua_entry`.
CREATE TABLE lua_table (hash BLOB PRIMARY KEY) WITHOUT ROWID;
";

const TABLES: [&str; 15] = [
    "derived",
    "objd",
    "catalog",
    "ref",
    "name_search",
    "name",
    "guid",
    "semiglobal",
    "string_search",
    "bhav_facet",
    "strings_facet",
    "txtr_facet",
    "lua_fact",
    "lua_entry",
    "lua_table",
];

/// The types anything is derived from.
const TYPES: [TypeId; 12] = [
    TypeId::BHAV,
    TypeId::BCON,
    TypeId::TTAB,
    TypeId::OBJF,
    TypeId::OBJD,
    TypeId::GLOB,
    TypeId::STR,
    TypeId::CTSS,
    TypeId::TTAS,
    TypeId::TXTR,
    TypeId::OLUA,
    TypeId::GLUA,
];

/// Whether the derived tables of the index in `schema` are of this version.
pub(crate) fn current(conn: &Connection, schema: &str) -> bool {
    conn.query_row(
        &format!("SELECT value FROM {schema}.meta WHERE key = 'derived'"),
        [],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|v| v.parse().ok())
        == Some(DERIVED_VERSION)
}

/// Creates the derived tables, or recreates them empty if they are of another version.
pub(crate) fn ensure_schema(conn: &Connection) -> Result<()> {
    if current(conn, "main") {
        return Ok(());
    }
    for table in TABLES {
        conn.execute_batch(&format!("DROP TABLE IF EXISTS main.{table}"))?;
    }
    conn.execute_batch(SCHEMA)?;
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('derived', ?1)",
        [DERIVED_VERSION.to_string()],
    )?;
    Ok(())
}

#[derive(Debug, Default, PartialEq)]
pub struct Derived {
    pub refs: Vec<Ref>,
    pub names: Vec<(&'static str, String)>,
    pub guid: Option<u32>,
    pub semiglobal: Option<u32>,
    /// Strings to search: (language, index, text).
    pub texts: Vec<(u8, u32, String)>,
    /// An OBJD's fields.
    pub fields: Option<Vec<u16>>,
    /// A CTSS table's catalog name and description by language.
    pub catalog: Vec<(u8, Option<String>, Option<String>)>,
    /// What the type's listings show of the content.
    pub facet: Option<Facet>,
    /// What an OLUA or GLUA's functions touch.
    pub lua_facts: Vec<LuaFact>,
}

/// One thing a Lua function touches, as a `lua_fact` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaFact {
    pub func: u32,
    pub kind: &'static str,
    pub name: String,
    pub arg: Option<u32>,
}

/// What a listing of a type shows of each of its resources besides their keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Facet {
    /// A tree's argument and local counts and its nodes.
    Tree { args: u8, locals: u8, nodes: u32 },
    /// A string table's US English strings and the first, cut to [`FIRST_STRING_CHARS`].
    Strings { entries: u32, first: Option<String> },
    /// A texture's pixel format code and its first image's size and mip levels.
    Texture {
        format: u32,
        width: u32,
        height: u32,
        mips: u32,
    },
}

/// The longest first string a facet keeps.
const FIRST_STRING_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub site: u32,
    pub via: &'static str,
    pub type_id: TypeId,
    pub scope: u8,
    pub instance: u32,
    pub sub: Option<u32>,
}

/// Reference scopes as stored.
pub const PRIVATE: u8 = 0;
pub const SEMIGLOBAL: u8 = 1;
pub const GLOBAL: u8 = 2;
pub const OWN: u8 = 3;
pub const BY_GUID: u8 = 4;
/// A Lua script, by the name its reference is stored with in `Outgoing::name`.
pub const BY_NAME: u8 = 5;

fn scope_code(scope: Option<Scope>) -> u8 {
    match scope {
        Some(Scope::Private) => PRIVATE,
        Some(Scope::Semiglobal) => SEMIGLOBAL,
        Some(Scope::Global) => GLOBAL,
        None => OWN,
    }
}

/// The scope of a tree instance, by its range.
pub fn tree_scope(instance: u32) -> Option<u8> {
    Scope::of_tree(instance).map(|s| scope_code(Some(s)))
}

fn tree_ref(site: u32, via: &'static str, instance: u32) -> Option<Ref> {
    Some(Ref {
        site,
        via,
        type_id: TypeId::BHAV,
        scope: tree_scope(instance)?,
        instance,
        sub: None,
    })
}

/// What is derived from contents `data` of type `type_id`; empty if they don't parse.
/// What an index keeps of one resource; strings in US English and the other `languages`.
pub fn derive(type_id: TypeId, data: &[u8], languages: &[u8]) -> Derived {
    let mut out = Derived::default();
    match type_id {
        TypeId::BHAV => {
            let Ok(bhav) = Bhav::parse(data) else { return out };
            out.names.push(("tree", filename_text(&bhav.filename)));
            out.facet = Some(Facet::Tree {
                args: bhav.arg_count,
                locals: bhav.local_count,
                nodes: bhav.nodes.len() as u32,
            });
            for r in references(&bhav) {
                let site = u32::from(r.node);
                let reference = match r.target {
                    Target::Tree { instance } => tree_ref(site, "call", u32::from(instance)),
                    Target::Constants { scope, instance, entry } => Some(Ref {
                        site,
                        via: "const",
                        type_id: TypeId::BCON,
                        scope: scope_code(scope),
                        instance: u32::from(instance),
                        sub: entry.map(u32::from),
                    }),
                    Target::Strings { scope, instance, index } => Some(Ref {
                        site,
                        via: "strings",
                        type_id: TypeId::STR,
                        scope: scope_code(scope),
                        instance: u32::from(instance),
                        sub: index.map(u32::from),
                    }),
                    Target::Object { guid } => Some(Ref {
                        site,
                        via: "object",
                        type_id: TypeId::OBJD,
                        scope: BY_GUID,
                        instance: guid,
                        sub: None,
                    }),
                    Target::Lua {
                        scope,
                        instance,
                        index,
                        objlua,
                    } => Some(Ref {
                        site,
                        via: if objlua { "lua" } else { "lua inline" },
                        type_id: TypeId::STR,
                        scope: scope_code(Some(scope)),
                        instance: u32::from(instance),
                        sub: index.map(u32::from),
                    }),
                };
                out.refs.extend(reference);
            }
        }
        TypeId::BCON => {
            if let Ok(bcon) = Bcon::parse(data) {
                out.names.push(("constants", filename_text(&bcon.filename)));
            }
        }
        TypeId::TTAB => {
            let Ok(ttab) = Ttab::parse(data) else { return out };
            if let TtabBody::Table(table) = &ttab.body {
                for (i, interaction) in table.interactions.iter().enumerate() {
                    let i = i as u32;
                    out.refs.extend(tree_ref(i, "action", u32::from(interaction.action)));
                    out.refs.extend(tree_ref(i, "guard", u32::from(interaction.guard)));
                }
            }
        }
        TypeId::OBJF => {
            let Ok(objf) = Objf::parse(data) else { return out };
            for (i, hook) in objf.hooks.iter().enumerate() {
                let i = i as u32;
                out.refs.extend(tree_ref(i, "hook guard", u32::from(hook.guard)));
                out.refs.extend(tree_ref(i, "hook", u32::from(hook.action)));
            }
        }
        TypeId::OBJD => {
            let Ok(o) = Objd::parse(data) else { return out };
            out.names.push(("object", filename_text(&o.filename)));
            out.guid = Some(o.guid()).filter(|&g| g != 0);
            out.fields = Some(o.fields.to_vec());
            let own = |via, type_id, field: usize| {
                let instance = u32::from(o.fields[field]);
                (instance != 0 && instance != 0xFFFF).then_some(Ref {
                    site: field as u32,
                    via,
                    type_id,
                    scope: OWN,
                    instance,
                    sub: None,
                })
            };
            out.refs
                .extend(own("interactions", TypeId::TTAB, objd::field::INTERACTION_TABLE_ID));
            out.refs
                .extend(own("catalog", TypeId::CTSS, objd::field::CATALOG_STRINGS_ID));
            out.refs.extend(own("slots", TypeId::SLOT, objd::field::SLOTS_ID));
        }
        TypeId::GLOB => {
            let Ok(glob) = Glob::parse(data) else { return out };
            if let (Some(group), Some(name)) = (glob.semiglobal_group(), glob.semiglobal_name()) {
                out.semiglobal = Some(group);
                out.names
                    .push(("semiglobal", String::from_utf8_lossy(name).trim().to_owned()));
            }
        }
        TypeId::STR | TypeId::CTSS | TypeId::TTAS => {
            let Ok(table) = StrTable::parse(data) else { return out };
            let strings = |lang: u8| -> Vec<String> {
                table
                    .language(lang)
                    .map(|e| decode(&e.value, lang).trim().to_owned())
                    .collect()
            };
            let english = strings(DEFAULT_LANGUAGE);
            out.facet = Some(Facet::Strings {
                entries: english.len() as u32,
                first: english
                    .first()
                    .filter(|t| !t.is_empty())
                    .map(|t| t.chars().take(FIRST_STRING_CHARS).collect()),
            });
            if type_id == TypeId::CTSS {
                let pick = |list: &[String], i: usize| list.get(i).filter(|t| !t.is_empty()).cloned();
                let en = (pick(&english, 0), pick(&english, 1));
                for lang in TRANSLATED {
                    let list = if lang == DEFAULT_LANGUAGE {
                        english.clone()
                    } else {
                        strings(lang)
                    };
                    let (name, description) = (pick(&list, 0), pick(&list, 1));
                    let differs = (name.is_some() && name != en.0) || (description.is_some() && description != en.1);
                    if lang == DEFAULT_LANGUAGE || differs {
                        out.catalog.push((lang, name, description));
                    }
                }
            }
            for &lang in std::iter::once(&DEFAULT_LANGUAGE).chain(languages.iter().filter(|&&l| l != DEFAULT_LANGUAGE))
            {
                let list = if lang == DEFAULT_LANGUAGE {
                    english.clone()
                } else {
                    strings(lang)
                };
                for (i, text) in list.into_iter().enumerate() {
                    let same = lang != DEFAULT_LANGUAGE && english.get(i) == Some(&text);
                    if !text.is_empty() && !same {
                        out.texts.push((lang, i as u32, text));
                    }
                }
            }
        }
        TypeId::OLUA | TypeId::GLUA => {
            let Ok(script) = Olua::parse(data) else { return out };
            out.names.push(("lua", script.name_lossy()));
            if let Ok(chunk) = script.chunk() {
                out.lua_facts = lua_facts(&chunk);
            }
        }
        TypeId::TXTR => {
            let Ok(txtr) = Txtr::parse(data) else { return out };
            out.facet = Some(Facet::Texture {
                format: txtr.format,
                width: txtr.width,
                height: txtr.height,
                mips: txtr.textures.first().map_or(0, Vec::len) as u32,
            });
        }
        _ => {}
    }
    out.names.retain(|(_, n)| !n.is_empty());
    out
}

/// The rows of what a chunk's functions touch.
fn lua_facts(chunk: &lua50::Chunk) -> Vec<LuaFact> {
    let facts = lua50::facts(chunk);
    let mut out = Vec::new();
    for (kind, list) in [
        ("global_read", &facts.globals_read),
        ("global_write", &facts.globals_written),
        ("field_read", &facts.fields_read),
        ("field_write", &facts.fields_written),
        ("call", &facts.calls),
    ] {
        out.extend(list.iter().map(|f| LuaFact {
            func: f.func,
            kind,
            name: f.name.clone(),
            arg: None,
        }));
    }
    out.extend(facts.slots.iter().map(|s| LuaFact {
        func: s.func,
        kind: "slot",
        name: s.callee.clone(),
        arg: Some(s.slot),
    }));
    out
}

/// What [`Index::derive`] did.
#[derive(Debug, Default)]
pub struct Derivation {
    pub contents: usize,
    pub refs: usize,
    pub texts: usize,
    /// Per-type facets stored.
    pub facets: usize,
    /// Rows of what Lua scripts touch, and the entries of the string tables Lua reads.
    pub lua_facts: usize,
    pub lua_entries: usize,
    pub seconds: f64,
}

impl Index {
    /// Derives references, names, GUIDs and text from every content not examined before,
    /// reading each from one package that holds it. Contents are not read from a package whose
    /// entries expand past its budget.
    /// Strings are searchable in US English and the other `languages`; a different set than
    /// the last derivation's derives everything again.
    pub fn derive(&mut self, languages: &[u8]) -> Result<Derivation> {
        self.write(|index| index.derive_contents(languages))
    }

    fn derive_contents(&mut self, languages: &[u8]) -> Result<Derivation> {
        let start = Instant::now();
        let mut out = Derivation::default();
        let mut languages: Vec<u8> = languages.iter().copied().filter(|&l| l != DEFAULT_LANGUAGE).collect();
        languages.sort();
        languages.dedup();
        let set = languages.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
        let indexed: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'languages'", [], |r| r.get(0))
            .ok();
        if indexed.as_deref() != Some(set.as_str()) {
            for table in TABLES {
                self.conn.execute_batch(&format!("DELETE FROM main.{table}"))?;
            }
            self.conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('languages', ?1)",
                [&set],
            )?;
        }
        let languages = &languages;
        let types: Vec<String> = TYPES.iter().map(|t| t.0.to_string()).collect();
        // One entry holding each content not examined yet: (package, entry index, type).
        let mut todo: HashMap<[u8; 16], (i64, usize, u32)> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.hash, e.package, e.idx, e.type FROM entry e
                 WHERE e.type IN ({}) AND e.hash IS NOT NULL
                   AND NOT EXISTS (SELECT 1 FROM derived d WHERE d.hash = e.hash)",
                types.join(", ")
            ))?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                todo.entry(r.get(0)?).or_insert((r.get(1)?, r.get(2)?, r.get(3)?));
            }
        }
        let paths: HashMap<i64, String> = {
            let mut stmt = self.conn.prepare("SELECT id, path FROM package")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        // Package path → (entry index, hash, type) of the contents to read from it.
        type Work = Vec<(usize, [u8; 16], u32)>;
        let mut by_package: HashMap<&str, Work> = HashMap::new();
        for (hash, (package, idx, type_id)) in &todo {
            if let Some(path) = paths.get(package) {
                by_package.entry(path).or_default().push((*idx, *hash, *type_id));
            }
        }
        let (send, receive) = mpsc::sync_channel::<([u8; 16], Derived)>(4096);
        let tx = &self.conn;
        std::thread::scope(|scope| -> Result<()> {
            let packages: Vec<_> = by_package.into_iter().collect();
            scope.spawn(move || {
                packages.par_iter().for_each_with(send, |send, (path, items)| {
                    let Ok(package) = crate::index::open_package(path) else {
                        return;
                    };
                    for &(idx, hash, type_id) in items {
                        let derived = match package.entries.get(idx).map(|e| package.read(e)) {
                            Some(Ok(data)) => derive(TypeId(type_id), &data, languages),
                            _ => Derived::default(),
                        };
                        let _ = send.send((hash, derived));
                    }
                });
            });
            let mut add_derived = tx.prepare("INSERT OR IGNORE INTO derived (hash) VALUES (?1)")?;
            let mut add_ref = tx.prepare(
                "INSERT INTO ref (hash, site, via, type, scope, instance, sub) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut add_name = tx.prepare("INSERT INTO name (hash, kind, name) VALUES (?1, ?2, ?3)")?;
            let mut add_name_search = tx.prepare("INSERT INTO name_search (rowid, name) VALUES (?1, ?2)")?;
            let mut add_guid = tx.prepare("INSERT INTO guid (guid, hash) VALUES (?1, ?2)")?;
            let mut add_semiglobal = tx.prepare("INSERT OR REPLACE INTO semiglobal (hash, grp) VALUES (?1, ?2)")?;
            let mut add_text =
                tx.prepare("INSERT INTO string_search (text, hash, idx, lang) VALUES (?1, ?2, ?3, ?4)")?;
            let mut add_objd = tx.prepare("INSERT OR REPLACE INTO objd (hash, fields) VALUES (?1, ?2)")?;
            let mut add_catalog =
                tx.prepare("INSERT OR REPLACE INTO catalog (hash, lang, name, description) VALUES (?1, ?2, ?3, ?4)")?;
            let mut add_tree_facet =
                tx.prepare("INSERT OR REPLACE INTO bhav_facet (hash, args, locals, nodes) VALUES (?1, ?2, ?3, ?4)")?;
            let mut add_strings_facet =
                tx.prepare("INSERT OR REPLACE INTO strings_facet (hash, entries, first) VALUES (?1, ?2, ?3)")?;
            let mut add_texture_facet = tx.prepare(
                "INSERT OR REPLACE INTO txtr_facet (hash, format, width, height, mips) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            let mut add_lua_fact =
                tx.prepare("INSERT INTO lua_fact (hash, func, kind, name, arg) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for (hash, d) in receive {
                if add_derived.execute([&hash])? == 0 {
                    continue;
                }
                out.contents += 1;
                for r in &d.refs {
                    add_ref.execute(params![hash, r.site, r.via, r.type_id.0, r.scope, r.instance, r.sub])?;
                }
                out.refs += d.refs.len();
                for (kind, name) in &d.names {
                    add_name.execute(params![hash, kind, name])?;
                    add_name_search.execute(params![tx.last_insert_rowid(), name])?;
                }
                if let Some(guid) = d.guid {
                    add_guid.execute(params![guid, hash])?;
                }
                if let Some(group) = d.semiglobal {
                    add_semiglobal.execute(params![hash, group])?;
                }
                for (lang, idx, text) in &d.texts {
                    add_text.execute(params![text, hash, idx, lang])?;
                }
                if let Some(fields) = &d.fields {
                    let bytes: Vec<u8> = fields.iter().flat_map(|f| f.to_le_bytes()).collect();
                    add_objd.execute(params![hash, bytes])?;
                }
                for (lang, name, description) in &d.catalog {
                    add_catalog.execute(params![hash, lang, name, description])?;
                }
                out.texts += d.texts.len();
                for f in &d.lua_facts {
                    add_lua_fact.execute(params![hash, f.func, f.kind, f.name, f.arg])?;
                }
                out.lua_facts += d.lua_facts.len();
                match &d.facet {
                    Some(Facet::Tree { args, locals, nodes }) => {
                        add_tree_facet.execute(params![hash, args, locals, nodes])?;
                    }
                    Some(Facet::Strings { entries, first }) => {
                        add_strings_facet.execute(params![hash, entries, first])?;
                    }
                    Some(Facet::Texture {
                        format,
                        width,
                        height,
                        mips,
                    }) => {
                        add_texture_facet.execute(params![hash, format, width, height, mips])?;
                    }
                    None => continue,
                }
                out.facets += 1;
            }
            Ok(())
        })?;
        out.lua_entries = self.derive_lua_entries()?;
        out.seconds = start.elapsed().as_secs_f64();
        Ok(out)
    }

    /// Stores the entries of the STR# contents a Lua primitive reads, by the instances the
    /// references name, for each not stored before. A table first seen under another instance
    /// is stored when the next derivation finds the instance referred to.
    fn derive_lua_entries(&mut self) -> Result<usize> {
        let instances: Vec<u32> = {
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT instance FROM ref WHERE type = ?1 AND via LIKE 'lua%'")?;
            let rows = stmt.query_map([TypeId::STR.0], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if instances.is_empty() {
            return Ok(0);
        }
        let list = instances.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        // One entry holding each content: (package path, entry index) by hash.
        let mut todo: HashMap<[u8; 16], (i64, usize)> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.hash, e.package, e.idx FROM entry e
                 WHERE e.type = ?1 AND e.instance IN ({list}) AND e.hash IS NOT NULL
                   AND NOT EXISTS (SELECT 1 FROM lua_table t WHERE t.hash = e.hash)"
            ))?;
            let mut rows = stmt.query([TypeId::STR.0])?;
            while let Some(r) = rows.next()? {
                todo.entry(r.get(0)?).or_insert((r.get(1)?, r.get(2)?));
            }
        }
        let paths: HashMap<i64, String> = {
            let mut stmt = self.conn.prepare("SELECT id, path FROM package")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut by_package: HashMap<&str, Vec<([u8; 16], usize)>> = HashMap::new();
        for (hash, (package, idx)) in &todo {
            if let Some(path) = paths.get(package) {
                by_package.entry(path).or_default().push((*hash, *idx));
            }
        }
        let tables: Vec<([u8; 16], LuaEntries)> = by_package
            .into_par_iter()
            .flat_map_iter(|(path, items)| {
                let package = crate::index::open_package(path).ok();
                items
                    .into_iter()
                    .map(|(hash, idx)| {
                        let entries = package
                            .as_ref()
                            .and_then(|p| p.read(p.entries.get(idx)?).ok())
                            .and_then(|data| StrTable::parse(&data).ok())
                            .map(|table| lua_entries(&table))
                            .unwrap_or_default();
                        (hash, entries)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut add_table = self
            .conn
            .prepare("INSERT OR IGNORE INTO lua_table (hash) VALUES (?1)")?;
        let mut add_entry = self
            .conn
            .prepare("INSERT OR REPLACE INTO lua_entry (hash, idx, name, inline) VALUES (?1, ?2, ?3, ?4)")?;
        let mut count = 0;
        for (hash, entries) in tables {
            add_table.execute([&hash])?;
            for (i, (name, inline)) in entries.into_iter().enumerate() {
                add_entry.execute(params![hash, i as u32, name, inline])?;
                count += 1;
            }
        }
        Ok(count)
    }
}

/// The rows of one STR# in `lua_entry`: each entry's string and whether it has inline source.
type LuaEntries = Vec<(String, bool)>;

/// A STR#'s US English entries as `lua_entry` rows: the string, and whether the description,
/// the source of an inline script, has any text.
fn lua_entries(table: &StrTable) -> LuaEntries {
    table
        .language(DEFAULT_LANGUAGE)
        .map(|e| {
            let inline = e.description.iter().any(|&b| b != 0 && !b.is_ascii_whitespace());
            (decode(&e.value, DEFAULT_LANGUAGE).trim().to_owned(), inline)
        })
        .collect()
}
