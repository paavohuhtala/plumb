//! The game's Lua engine API: every function and constant the executable registers, read by
//! static analysis (`docs/research/r3-lua-api.md`, `docs/research/data/lua-api.json`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::OnceLock;

use plumb_api as api;
use serde::Deserialize;

const DATA: &str = include_str!("../../../docs/research/data/lua-api.json");

#[derive(Deserialize)]
struct Data {
    lua: String,
    states: BTreeMap<String, String>,
    effects: BTreeMap<String, String>,
    functions: Vec<Function>,
    constants: Vec<Constant>,
}

#[derive(Deserialize)]
struct Function {
    name: String,
    call: String,
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    table: Option<String>,
    states: Vec<String>,
    params: Vec<Param>,
    variadic: bool,
    results: u32,
    #[serde(default)]
    result_types: Vec<String>,
    effect: String,
    #[serde(default)]
    errors: Vec<String>,
    exe_address: String,
}

#[derive(Deserialize)]
struct Param {
    index: u32,
    types: Vec<String>,
}

#[derive(Deserialize)]
struct Constant {
    name: String,
    #[serde(default)]
    class: Option<String>,
    value: serde_json::Value,
}

/// The whole API, grouped by global, namespace table and class.
pub fn api() -> &'static api::LuaApi {
    static API: OnceLock<api::LuaApi> = OnceLock::new();
    API.get_or_init(|| build(serde_json::from_str(DATA).expect("lua-api.json parses")))
}

fn build(d: Data) -> api::LuaApi {
    let mut owners: BTreeMap<String, api::LuaOwner> = BTreeMap::new();
    let owner = |owners: &mut BTreeMap<String, api::LuaOwner>, name: &str, kind: api::LuaOwnerKind| {
        owners
            .entry(name.to_owned())
            .or_insert_with(|| api::LuaOwner {
                name: name.to_owned(),
                kind,
                functions: Vec::new(),
                constants: Vec::new(),
            })
            .functions
            .len()
    };
    for f in d.functions {
        let (owner_name, kind, id) = match (&f.class, &f.table) {
            (Some(c), _) => (c.clone(), api::LuaOwnerKind::Class, format!("plumb:lua/{c}:{}", f.name)),
            (None, Some(t)) => (
                t.clone(),
                api::LuaOwnerKind::Namespace,
                format!("plumb:lua/{t}.{}", f.name),
            ),
            (None, None) => (
                String::new(),
                api::LuaOwnerKind::Global,
                format!("plumb:lua/{}", f.name),
            ),
        };
        owner(&mut owners, &owner_name, kind);
        let mut params: Vec<api::LuaParam> = f
            .params
            .iter()
            .map(|p| api::LuaParam {
                index: p.index,
                types: p.types.clone(),
            })
            .collect();
        params.sort_by_key(|p| p.index);
        owners
            .get_mut(&owner_name)
            .expect("inserted")
            .functions
            .push(api::LuaFunction {
                id,
                name: f.name,
                call: f.call,
                states: f.states,
                params,
                variadic: f.variadic,
                results: f.results,
                result_types: f.result_types,
                effect: f.effect,
                errors: f.errors,
                address: f.exe_address,
            });
    }
    for c in d.constants {
        let name = c.class.unwrap_or_default();
        let kind = if name.is_empty() {
            api::LuaOwnerKind::Global
        } else {
            api::LuaOwnerKind::Class
        };
        owner(&mut owners, &name, kind);
        owners
            .get_mut(&name)
            .expect("inserted")
            .constants
            .push(api::LuaConstant {
                name: c.name,
                value: c.value.to_string(),
            });
    }
    api::LuaApi {
        lua: d.lua,
        states: d
            .states
            .into_iter()
            .map(|(name, description)| api::LuaTerm { name, description })
            .collect(),
        effects: d
            .effects
            .into_iter()
            .map(|(name, description)| api::LuaTerm { name, description })
            .collect(),
        owners: owners.into_values().collect(),
    }
}

/// A function's call form: `nBusiness.LotHasBusiness(p1: integer) -> boolean`.
pub fn signature(owner: &api::LuaOwner, f: &api::LuaFunction) -> String {
    let mut params: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("p{}: {}", p.index, types(&p.types)))
        .collect();
    if f.variadic || f.params.is_empty() {
        params.push("...".to_owned());
    }
    let head = match (owner.kind, f.call.as_str()) {
        (api::LuaOwnerKind::Global, _) => f.name.clone(),
        (_, "method") => format!("{}:{}", owner.name, f.name),
        _ => format!("{}.{}", owner.name, f.name),
    };
    let results: Vec<&str> = (0..f.results as usize)
        .map(|i| f.result_types.get(i).map_or("any", String::as_str))
        .collect();
    match results.len() {
        0 => format!("{head}({})", params.join(", ")),
        _ => format!("{head}({}) -> {}", params.join(", "), results.join(", ")),
    }
}

fn types(t: &[String]) -> String {
    if t.is_empty() { "any".to_owned() } else { t.join("|") }
}

/// The ids and signatures of at most `limit` functions whose name contains `text`, ignoring
/// case, for search.
pub fn find(text: &str, limit: usize) -> Vec<(String, String)> {
    let q = text.to_lowercase();
    if q.len() < 3 {
        return Vec::new();
    }
    api()
        .owners
        .iter()
        .flat_map(|o| o.functions.iter().map(move |f| (o, f)))
        .filter(|(_, f)| f.name.to_lowercase().contains(&q))
        .take(limit)
        .map(|(o, f)| (f.id.clone(), signature(o, f)))
        .collect()
}

/// The functions whose name or owner contains `query`, ignoring case, as text for agents.
pub fn search(query: &str, limit: usize) -> String {
    let q = query.to_lowercase();
    let api = api();
    let mut out = String::new();
    let mut n = 0;
    for owner in &api.owners {
        for f in &owner.functions {
            if !matches(owner, f, &q) {
                continue;
            }
            n += 1;
            if n > limit {
                continue;
            }
            let _ = writeln!(out, "{}  [{}; {}]", signature(owner, f), f.effect, f.states.join(", "));
            for e in &f.errors {
                let _ = writeln!(out, "    raises \"{e}\"");
            }
        }
    }
    if n > limit {
        let _ = writeln!(out, "… and {} more", n - limit);
    }
    if n == 0 {
        out.push_str("no matching functions\n");
    }
    out
}

/// The API cut down to what [`search`] lists: the first `limit` functions whose name or owner
/// contains `query`, ignoring case, under their owners, without the owners' constants.
pub fn search_api(query: &str, limit: usize) -> api::LuaApi {
    let q = query.to_lowercase();
    let api = api();
    let mut left = limit;
    let mut owners = Vec::new();
    for owner in &api.owners {
        let functions: Vec<_> = owner
            .functions
            .iter()
            .filter(|f| matches(owner, f, &q))
            .take(left)
            .cloned()
            .collect();
        left -= functions.len();
        if !functions.is_empty() {
            owners.push(api::LuaOwner {
                name: owner.name.clone(),
                kind: owner.kind,
                functions,
                constants: Vec::new(),
            });
        }
    }
    api::LuaApi {
        lua: api.lua.clone(),
        states: api.states.clone(),
        effects: api.effects.clone(),
        owners,
    }
}

/// Whether `query`, in lower case, is in the function's name or its owner's.
fn matches(owner: &api::LuaOwner, f: &api::LuaFunction, query: &str) -> bool {
    f.name.to_lowercase().contains(query) || owner.name.to_lowercase().contains(query)
}

/// What a Lua script outside the newest pack's `ObjectScripts.package` does.
pub const NO_EFFECT_NOTE: &str = "Lua outside the newest pack's ObjectScripts.package never loads";

/// The note on a Lua script copy in `layer`: the user layer's never load.
pub fn no_effect(type_id: plumb_core::TypeId, layer: api::Layer) -> Option<&'static str> {
    let script = type_id == plumb_core::TypeId::OLUA || type_id == plumb_core::TypeId::GLUA;
    (script && layer == api::Layer::User).then_some(NO_EFFECT_NOTE)
}

/// The engine functions Lua code reaches by path: `Owner.f` for namespaces, `f` for globals and
/// `Class:f` for the methods of a class.
fn engine_paths() -> &'static std::collections::HashSet<String> {
    static PATHS: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
    PATHS.get_or_init(|| {
        let mut out = std::collections::HashSet::new();
        for owner in &api().owners {
            for f in &owner.functions {
                out.insert(match (owner.kind, f.call.as_str()) {
                    (api::LuaOwnerKind::Global, _) => f.name.clone(),
                    (_, "method") => format!("{}:{}", owner.name, f.name),
                    _ => format!("{}.{}", owner.name, f.name),
                });
            }
        }
        out
    })
}

/// The path of the engine function a call path names (`nBusiness.LotHasBusiness`, `GetTemp`),
/// or none if the API has no such function.
pub fn engine_function(path: &str) -> Option<String> {
    engine_paths().contains(path).then(|| path.to_owned())
}

/// Why `resource read` shows an OLUA or GLUA resource as text although it is raw.
pub const DISASSEMBLY_NOTE: &str = "Lua 5.0 bytecode, shown disassembled; unpack writes it raw";
pub const DECOMPILE_NOTE: &str = "Lua 5.0 bytecode, shown decompiled; unpack writes it raw";

/// How a Lua script reads: as the source that compiles back to its bytes, or as the listing of
/// its instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaView {
    Source,
    Listing,
}

/// A Lua script's text and what to tell the reader about it.
pub struct LuaText {
    pub text: String,
    pub note: String,
}

/// The read-only view of an OLUA or GLUA resource. `None` for other types; an error when the
/// container or chunk can't be read. A chunk that can't be decompiled reads as its listing,
/// with the place the decompiler stopped in the note.
pub fn view(type_id: plumb_core::TypeId, data: &[u8], view: LuaView) -> Option<anyhow::Result<LuaText>> {
    if type_id != plumb_core::TypeId::OLUA && type_id != plumb_core::TypeId::GLUA {
        return None;
    }
    Some(read_script(type_id, data, view))
}

fn read_script(type_id: plumb_core::TypeId, data: &[u8], view: LuaView) -> anyhow::Result<LuaText> {
    let olua = plumb_resources::Olua::parse(data)?;
    let chunk = olua.chunk()?;
    let listing = |note: String| LuaText {
        text: format!(
            "{type_id} {}, version {}\n\n{}",
            olua.name_lossy(),
            olua.version,
            lua50::listing(&chunk)
        ),
        note,
    };
    if view == LuaView::Listing {
        return Ok(listing(DISASSEMBLY_NOTE.to_owned()));
    }
    match lua50::decompile::decompile_with(&chunk, Some(&format!("{type_id} {}", olua.name_lossy()))) {
        Ok(text) => Ok(LuaText {
            text,
            note: DECOMPILE_NOTE.to_owned(),
        }),
        Err(e) => Ok(listing(format!("{DISASSEMBLY_NOTE}; can't decompile ({e})"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_api_lists_what_search_prints() {
        let count = |a: &api::LuaApi| a.owners.iter().map(|o| o.functions.len()).sum::<usize>();
        let all = search_api("business", usize::MAX);
        assert!(all.owners.iter().any(|o| o.name == "nBusiness"));
        assert_eq!(
            search("business", usize::MAX)
                .lines()
                .filter(|l| !l.starts_with(' '))
                .count(),
            count(&all)
        );
        let some = search_api("business", 2);
        assert_eq!(count(&some), 2.min(count(&all)));
        assert!(search_api("no such function anywhere", 10).owners.is_empty());
    }

    #[test]
    fn finds_engine_functions_by_path() {
        assert_eq!(
            engine_function("nBusiness.LotHasBusiness").as_deref(),
            Some("nBusiness.LotHasBusiness")
        );
        assert!(engine_function("GetTemp").is_some());
        assert!(engine_function("Shop2Tuning.Price").is_none());
        assert!(no_effect(plumb_core::TypeId::OLUA, api::Layer::User).is_some());
        assert!(no_effect(plumb_core::TypeId::OLUA, api::Layer::Game).is_none());
        assert!(no_effect(plumb_core::TypeId::BHAV, api::Layer::User).is_none());
    }

    #[test]
    fn groups_the_api_by_owner() {
        let api = api();
        let business = api.owners.iter().find(|o| o.name == "nBusiness").unwrap();
        assert_eq!(business.kind, api::LuaOwnerKind::Namespace);
        let f = business.functions.iter().find(|f| f.name == "LotHasBusiness").unwrap();
        assert_eq!(f.id, "plumb:lua/nBusiness.LotHasBusiness");
        assert_eq!(
            signature(business, f),
            "nBusiness.LotHasBusiness(p1: integer) -> boolean"
        );
        let inventory = api.owners.iter().find(|o| o.name == "Inventory").unwrap();
        assert!(inventory.constants.iter().any(|c| c.name == "kTypeGlobal"));
        assert!(search("GetString", 5).contains("GetString(p1: integer, p2: integer, p3: integer) -> string"));
    }

    fn script(chunk: &[u8]) -> Vec<u8> {
        let mut data = vec![0, 0, 0, 0, 5, 0, 0, 0];
        data.extend_from_slice(b"Outer");
        data.extend_from_slice(chunk);
        data
    }

    #[test]
    fn lists_lua_resources() {
        let data = script(include_bytes!("../../lua50/tests/fixtures/closures.luac"));
        let t = view(plumb_core::TypeId::OLUA, &data, LuaView::Listing)
            .unwrap()
            .unwrap();
        assert!(
            t.text.starts_with("OLUA Outer, version 0\n\nfunction main (params 0, "),
            "{}",
            t.text
        );
        assert!(t.text.contains("function main.0.0.0"));
        assert_eq!(t.note, DISASSEMBLY_NOTE);
        let global = view(plumb_core::TypeId::GLUA, &data, LuaView::Listing)
            .unwrap()
            .unwrap();
        assert!(global.text.starts_with("GLUA Outer, "));
        assert!(view(plumb_core::TypeId::BHAV, &data, LuaView::Source).is_none());
        let err = view(plumb_core::TypeId::OLUA, &data[..data.len() - 1], LuaView::Source)
            .unwrap()
            .err()
            .unwrap();
        assert!(err.to_string().contains("ends early"), "{err}");
        assert!(view(plumb_core::TypeId::OLUA, &[1], LuaView::Source).unwrap().is_err());
    }

    #[test]
    fn decompiles_lua_resources() {
        let data = script(include_bytes!("../../lua50/tests/fixtures/closures.luac"));
        let t = view(plumb_core::TypeId::OLUA, &data, LuaView::Source).unwrap().unwrap();
        assert!(t.text.starts_with("-- OLUA Outer\n"), "{}", t.text);
        assert!(t.text.contains("function MakeCounter(a1_1)"), "{}", t.text);
        assert_eq!(t.note, DECOMPILE_NOTE);

        // A chunk the decompiler cannot read falls back to the listing, with where it stopped.
        let mut chunk = lua50::Chunk::read(include_bytes!("../../lua50/tests/fixtures/globals.luac")).unwrap();
        chunk
            .main
            .code
            .insert(0, lua50::Instruction::asbx(lua50::OpCode::Jmp, 0, 3));
        let t = view(plumb_core::TypeId::OLUA, &script(&chunk.write()), LuaView::Source)
            .unwrap()
            .unwrap();
        assert!(
            t.text.starts_with("OLUA Outer, version 0\n\nfunction main"),
            "{}",
            t.text
        );
        assert!(t.note.contains("can't decompile (main at "), "{}", t.note);
    }
}
