//! Entities: typed views over the resources of the effective view ([design](../../../docs/ide-design.md#entities)).
//! An object is an OBJD with the parts of its group; a tree is a BHAV with its names, owners,
//! callers and callees. Every client gets them from here: the web UI as JSON, MCP and the CLI
//! through `text`.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, bail};
use plumb_api as api;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_db::{GLOBAL_GROUP, GroupQuery, GroupView, Groups, Index, KeyQuery, Role, Winner};
use plumb_resources::str::DEFAULT_LANGUAGE;
use plumb_resources::tprp::TprpBody;
use plumb_resources::ttab::{Motives, TtabBody};
use plumb_resources::{Bcon, Bhav, Objd, Objf, StrTable, Tprp, Ttab, objd};
use plumb_source::Resources as _;
use simantics_asm::Scope;
use simantics_asm::forms::objf::event_name;
use simantics_asm::forms::str::decode;
use simantics_asm::forms::ttab::{flag_names, group_name, inverts_ages, motive_name};

use crate::catalog;
use crate::workspace::{BadRequest, NotFound, layer, parse_key};

const GLOBAL: i64 = GLOBAL_GROUP as i64;

/// What a URI names: an entity, or any other resource by key.
pub enum Address {
    /// `plumb:object/<guid>`, or an OBJD key.
    Object(ObjectAddress),
    /// `plumb:tree/<group>/<instance>`, or a BHAV key.
    Tree(KeyQuery),
    /// `plumb:library/<group>`: a semi-global group.
    Library(u32),
    /// `plumb:lua/<script name>`, or an OLUA or GLUA key.
    Lua(ScriptAddress),
    Resource(KeyQuery),
}

pub enum ScriptAddress {
    /// The script the game's Lua state knows by this name.
    Name(String),
    Key(KeyQuery),
}

pub enum ObjectAddress {
    Guid(u32),
    Key(KeyQuery),
}

impl Address {
    pub fn parse(uri: &str) -> Result<Self> {
        let rest = uri.strip_prefix("plumb:").unwrap_or(uri);
        if let Some(guid) = rest.strip_prefix("object/") {
            return match u32::from_str_radix(guid.trim_start_matches("0x"), 16) {
                Ok(guid) => Ok(Self::Object(ObjectAddress::Guid(guid))),
                Err(_) => bail!(BadRequest(format!("{uri}: expected object/<GUID in hex>"))),
            };
        }
        if let Some(group) = rest.strip_prefix("library/") {
            return match u32::from_str_radix(group.trim_start_matches("0x"), 16) {
                Ok(group) => Ok(Self::Library(group)),
                Err(_) => bail!(BadRequest(format!("{uri}: expected library/<group in hex>"))),
            };
        }
        if let Some(tree) = rest.strip_prefix("tree/") {
            return Ok(Self::Tree(parse_key(&format!("BHAV/{tree}"))?));
        }
        if let Some(name) = rest.strip_prefix("lua/") {
            return Ok(Self::Lua(ScriptAddress::Name(name.to_owned())));
        }
        let key = parse_key(uri)?;
        Ok(match key.type_id {
            TypeId::OBJD => Self::Object(ObjectAddress::Key(key)),
            TypeId::BHAV => Self::Tree(key),
            TypeId::OLUA | TypeId::GLUA => Self::Lua(ScriptAddress::Key(key)),
            _ => Self::Resource(key),
        })
    }
}

/// The script an address names. A name is looked up in the game layer, which is the only one that
/// loads.
pub fn script_key(index: &Index, address: ScriptAddress) -> Result<KeyQuery> {
    match address {
        ScriptAddress::Key(key) => Ok(key),
        ScriptAddress::Name(name) => match index.lua_script(&name)? {
            Some(key) => Ok(key),
            None => bail!(NotFound(format!("no loaded Lua script is named {name}"))),
        },
    }
}

fn tree_uri(key: &KeyQuery) -> String {
    format!("plumb:tree/{}/{:X}", key.group, key.instance)
}

/// String `i` of `table` in `lang`, falling back to US English, and the US English text where it
/// differs.
fn localized(table: &StrTable, lang: u8, i: usize) -> (Option<String>, Option<String>) {
    let get = |l: u8| {
        let text = decode(&table.get(l, i)?.value, l).trim().to_owned();
        (!text.is_empty()).then_some(text)
    };
    let en = get(DEFAULT_LANGUAGE);
    if lang == DEFAULT_LANGUAGE {
        return (en, None);
    }
    match get(lang) {
        Some(text) => {
            let en = en.filter(|e| *e != text);
            (Some(text), en)
        }
        None => (en, None),
    }
}

/// The text up to the first NUL, trimmed; `None` if that leaves nothing.
fn text(bytes: &[u8]) -> Option<String> {
    let bytes = &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())];
    let text = String::from_utf8_lossy(bytes).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// The resources of one group, read from the effective view.
struct Group<'a> {
    index: &'a Index,
    scope: i64,
    view: GroupView,
    /// (type, instance) → key, resource word 0 preferred.
    keys: HashMap<(TypeId, u32), ResourceKey>,
    /// The language strings are counted in.
    lang: u8,
}

impl<'a> Group<'a> {
    fn new(index: &'a Index, scope: i64) -> Result<Self> {
        let view = index.group_view(&[scope])?;
        let mut keys = HashMap::new();
        for key in view.keys() {
            let slot = keys.entry((key.type_id, key.instance)).or_insert(key);
            if key.resource == 0 {
                *slot = key;
            }
        }
        Ok(Self {
            index,
            scope,
            view,
            keys,
            lang: DEFAULT_LANGUAGE,
        })
    }

    fn in_language(self, lang: u8) -> Self {
        Self { lang, ..self }
    }

    fn get(&self, type_id: TypeId, instance: u32) -> Option<Vec<u8>> {
        let key = self.keys.get(&(type_id, instance))?;
        Some(self.view.get(key)?.into_owned())
    }

    /// The instances of `type_id`, in order.
    fn instances(&self, type_id: TypeId) -> Vec<u32> {
        let mut out: Vec<u32> = self
            .keys
            .keys()
            .filter(|(t, _)| *t == type_id)
            .map(|(_, i)| *i)
            .collect();
        out.sort();
        out
    }

    fn key(&self, type_id: TypeId, instance: u32) -> Result<KeyQuery> {
        self.index.key_of(type_id, self.scope, instance, 0)
    }

    fn strings(&self, type_id: TypeId, instance: u32) -> Option<StrTable> {
        StrTable::parse(&self.get(type_id, instance)?).ok()
    }

    fn tree_name(&self, instance: u32) -> Option<String> {
        self.view.tree_name(self.keys.get(&(TypeId::BHAV, instance))?)
    }

    fn trees(&self) -> Result<Vec<api::Named>> {
        self.instances(TypeId::BHAV)
            .into_iter()
            .map(|i| {
                Ok(api::Named {
                    key: self.key(TypeId::BHAV, i)?.to_string(),
                    name: self.tree_name(i),
                })
            })
            .collect()
    }

    /// The constant tables, with their number of values.
    fn constants(&self) -> Result<Vec<api::Table>> {
        let mut out = Vec::new();
        for i in self.instances(TypeId::BCON) {
            let bcon = self.get(TypeId::BCON, i).and_then(|d| Bcon::parse(&d).ok());
            out.push(api::Table {
                key: self.key(TypeId::BCON, i)?.to_string(),
                name: bcon.as_ref().and_then(|b| text(&b.filename)),
                count: bcon.map_or(0, |b| b.values.len() as u32),
            });
        }
        Ok(out)
    }

    /// Every resource in the group, by type name and instance.
    fn files(&self) -> Result<Vec<api::Named>> {
        let mut keys = self.view.keys();
        keys.sort_by_key(|k| (k.type_id.name(), k.instance, k.resource));
        keys.dedup();
        keys.into_iter()
            .map(|k| {
                let key = self.index.key_of(k.type_id, self.scope, k.instance, k.resource)?;
                Ok(api::Named {
                    name: self.index.name_of(&key)?,
                    key: key.to_string(),
                })
            })
            .collect()
    }

    /// The CTSS, TTAs and STR# tables, with their number of strings in the group's language, or
    /// of US English strings without any.
    fn string_tables(&self) -> Result<Vec<api::Table>> {
        let mut out = Vec::new();
        for type_id in [TypeId::CTSS, TypeId::TTAS, TypeId::STR] {
            for i in self.instances(type_id) {
                let table = self.strings(type_id, i);
                out.push(api::Table {
                    key: self.key(type_id, i)?.to_string(),
                    name: table.as_ref().and_then(|t| text(&t.filename)),
                    count: table.map_or(0, |t| match t.language(self.lang).count() {
                        0 => t.language(DEFAULT_LANGUAGE).count() as u32,
                        n => n as u32,
                    }),
                });
            }
        }
        Ok(out)
    }
}

/// Where a tree instance named from code in group `own` lands: its own group, its library or
/// the global group. `None` for a private or semi-global instance from shared code.
fn tree_group(groups: &Groups, own: i64, instance: u32) -> Option<i64> {
    let shared = own == GLOBAL || groups.is_semiglobal(own);
    match Scope::of_tree(instance)? {
        Scope::Global => Some(GLOBAL),
        Scope::Private if !shared => Some(own),
        Scope::Semiglobal => groups
            .semiglobal_of(own)
            .or_else(|| groups.is_semiglobal(own).then_some(own)),
        _ => None,
    }
}

fn tree_link(index: &Index, groups: &Groups, own: i64, instance: u32) -> Result<api::TreeLink> {
    let mut tree = None;
    if let Some(group) = tree_group(groups, own, instance)
        && index.winner(TypeId::BHAV, group, instance, 0)?.is_some()
    {
        let key = index.key_of(TypeId::BHAV, group, instance, 0)?;
        tree = Some(api::Named {
            name: index.name_of(&key)?,
            key: key.to_string(),
        });
    }
    Ok(api::TreeLink { instance, tree })
}

fn library(index: &Index, groups: &Groups, group: i64) -> Result<api::Library> {
    let trees = Group::new(index, group)?.instances(TypeId::BHAV).len();
    Ok(api::Library {
        group: index.group_text(group)?,
        name: index.semiglobal_name(group)?,
        trees: trees as u32,
        users: groups.users(group).len() as u32,
    })
}

/// The semi-global library in `group`: its trees and tables, and the objects whose GLOB names
/// it.
pub fn library_entity(index: &Index, groups: &Groups, group: u32, lang: u8) -> Result<api::LibraryEntity> {
    let scope = i64::from(group);
    if !groups.is_semiglobal(scope) {
        bail!(BadRequest(format!(
            "no loaded GLOB names group {group:08X} as its library"
        )));
    }
    let lib = Group::new(index, scope)?.in_language(lang);
    let mut users = Vec::new();
    let mut user_groups = groups.users(scope).to_vec();
    user_groups.sort();
    for user in user_groups {
        let objects = Group::new(index, user)?;
        let key = match objects.instances(TypeId::OBJD).first() {
            Some(&i) => objects.key(TypeId::OBJD, i)?,
            None => objects.key(
                TypeId::GLOB,
                objects.instances(TypeId::GLOB).first().copied().unwrap_or(0),
            )?,
        };
        users.push(api::Named {
            name: index.name_of(&key)?,
            key: key.to_string(),
        });
    }
    let trees = lib.trees()?;
    Ok(api::LibraryEntity {
        uri: format!("plumb:library/{group:08X}"),
        library: api::Library {
            group: format!("{group:08X}"),
            name: index.semiglobal_name(scope)?,
            trees: trees.len() as u32,
            users: users.len() as u32,
        },
        users,
        trees,
        constants: lib.constants()?,
        strings: lib.string_tables()?,
    })
}

fn objd_key(index: &Index, address: ObjectAddress) -> Result<KeyQuery> {
    match address {
        ObjectAddress::Key(key) => Ok(key),
        ObjectAddress::Guid(guid) => match index.objects_with_guid(guid)?.into_iter().next() {
            Some(key) => Ok(key),
            None => bail!(BadRequest(format!("no loaded object has GUID 0x{guid:08X}"))),
        },
    }
}

/// The names of the set bits of a TTAB interaction's two flag words.
fn flags(format: u32, flags: u16, flags2: u16) -> Vec<String> {
    let mut out = Vec::new();
    for (bits, second) in [(flags, false), (flags2, true)] {
        let names = flag_names(format, second);
        out.extend((0..16).filter(|b| bits & 1 << b != 0).map(|b| names[b].to_owned()));
    }
    out
}

/// Who may use an interaction: the game picks the bit of the Sim's age and species
/// ([research](../../../docs/research/r3-ttab-flags.md#who-may-use-an-interaction)). Formats
/// 0x44 to 0x51 store the children and adults bits inverted.
fn who(format: u32, flags: u16, flags2: u16) -> Vec<String> {
    let word = u32::from(flags) | u32::from(flags2) << 16;
    let word = if inverts_ages(format) { word ^ 0x50 } else { word };
    [
        (6, "adults"),
        (4, "children"),
        (11, "teens"),
        (10, "elders"),
        (9, "toddlers"),
        (16, "babies"),
        (12, "adult_big_dogs"),
        (26, "elder_big_dogs"),
        (28, "adult_small_dogs"),
        (29, "elder_small_dogs"),
        (24, "puppies"),
        (13, "adult_cats"),
        (27, "elder_cats"),
        (25, "kittens"),
    ]
    .into_iter()
    .filter(|&(bit, _)| word & 1 << bit != 0)
    .map(|(_, name)| name.to_owned())
    .collect()
}

/// The nonzero human motive advertisements of an interaction, the groups with the same values
/// merged, in motive order.
fn adverts(format: u32, motives: &Motives) -> Vec<api::Advert> {
    let groups = match motives {
        Motives::Groups(groups) => groups,
        Motives::Tables { human, .. } => human,
    };
    let mut out: Vec<api::Advert> = Vec::new();
    let mut order = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        for (m, e) in group.iter().enumerate() {
            if e.delta == 0 && e.min == 0 {
                continue;
            }
            let motive = motive_name(m);
            let (delta, min) = (i32::from(e.delta), i32::from(e.min));
            match out
                .iter_mut()
                .find(|a| a.motive == motive && a.delta == delta && a.min == min)
            {
                Some(a) => a.groups.push(group_name(format, g)),
                None => {
                    order.push(m);
                    out.push(api::Advert {
                        motive,
                        delta,
                        min,
                        groups: vec![group_name(format, g)],
                    });
                }
            }
        }
    }
    let mut ranked: Vec<(usize, api::Advert)> = order.into_iter().zip(out).collect();
    ranked.sort_by_key(|(m, _)| *m);
    ranked.into_iter().map(|(_, a)| a).collect()
}

/// The object an address names: an OBJD and the parts of its group.
/// The object an address names, its strings in `lang`.
pub fn object(index: &Index, groups: &Groups, address: ObjectAddress, lang: u8) -> Result<api::Object> {
    let key = objd_key(index, address)?;
    let Some(winner) = index.winner_of(&key)? else {
        bail!(NotFound(format!("{key} is not loaded")));
    };
    let objd = Objd::parse(&index.contents(&winner)?)?;
    let scope = key.scope();
    let group = Group::new(index, scope)?.in_language(lang);
    let field = |f: usize| u32::from(objd.fields[f]);

    let catalog = group.strings(TypeId::CTSS, field(objd::field::CATALOG_STRINGS_ID));
    let catalog_text = |i| catalog.as_ref().map_or((None, None), |t| localized(t, lang, i));
    let (name, name_en) = catalog_text(0);
    let (description, description_en) = catalog_text(1);

    let master = objd.fields[objd::field::MULTI_TILE_MASTER_ID];
    let mut tiles = Vec::new();
    let mut others = Vec::new();
    for i in group.instances(TypeId::OBJD) {
        if i == key.instance {
            continue;
        }
        let Some(other) = group.get(TypeId::OBJD, i).and_then(|d| Objd::parse(&d).ok()) else {
            continue;
        };
        let named = api::Named {
            key: group.key(TypeId::OBJD, i)?.to_string(),
            name: text(&other.filename),
        };
        if master != 0 && other.fields[objd::field::MULTI_TILE_MASTER_ID] == master {
            tiles.push(named);
        } else {
            others.push(named);
        }
    }

    let mut interactions = Vec::new();
    let table_id = field(objd::field::INTERACTION_TABLE_ID);
    if let Some(Ok(ttab)) = group.get(TypeId::TTAB, table_id).map(|d| Ttab::parse(&d))
        && let TtabBody::Table(table) = &ttab.body
    {
        let menu = group.strings(TypeId::TTAS, table_id);
        for (i, it) in table.interactions.iter().enumerate() {
            let link = |instance: u16| tree_link(index, groups, scope, u32::from(instance));
            let (text, text_en) = menu
                .as_ref()
                .map_or((None, None), |m| localized(m, lang, it.string_index as usize));
            interactions.push(api::Interaction {
                index: i as u32,
                menu: text,
                menu_en: text_en,
                action: link(it.action)?,
                guard: if it.guard == 0 { None } else { Some(link(it.guard)?) },
                flags: flags(table.format, it.flags, it.flags2),
                who: who(table.format, it.flags, it.flags2),
                autonomy: it.autonomy,
                adverts: adverts(table.format, &it.motives),
            });
        }
    }

    let mut events = Vec::new();
    if let Some(Ok(objf)) = group.get(TypeId::OBJF, key.instance).map(|d| Objf::parse(&d)) {
        for (i, hook) in objf.hooks.iter().enumerate() {
            if hook.action == 0 && hook.guard == 0 {
                continue;
            }
            let link = |instance: u16| -> Result<Option<api::TreeLink>> {
                match instance {
                    0 => Ok(None),
                    i => Ok(Some(tree_link(index, groups, scope, u32::from(i))?)),
                }
            };
            events.push(api::EventHook {
                index: i as u32,
                event: event_name(i),
                action: link(hook.action)?,
                guard: link(hook.guard)?,
            });
        }
    }

    let library = match groups.semiglobal_of(scope) {
        Some(lib) => Some(library(index, groups, lib)?),
        None => None,
    };
    // The OBJDs sharing the GUID, the one the game uses first.
    let mut same_guid = Vec::new();
    if objd.guid() != 0 {
        for other in index.objects_with_guid(objd.guid())? {
            same_guid.push(api::Named {
                name: index.name_of(&other)?,
                key: other.to_string(),
            });
        }
    }
    let (shadowed_by, shadows) = match same_guid.first() {
        Some(first) if first.key != key.to_string() => (Some(first.clone()), Vec::new()),
        Some(_) => (None, same_guid.split_off(1)),
        None => (None, Vec::new()),
    };
    Ok(api::Object {
        uri: format!("plumb:object/{:08X}", objd.guid()),
        key: key.to_string(),
        definition: text(&objd.filename).unwrap_or_default(),
        name,
        description,
        name_en,
        description_en,
        guid: objd.guid(),
        price: field(objd::field::PRICE),
        category: catalog::category_path(&objd.fields),
        ratings: catalog::ratings(&objd.fields),
        group: key.group.to_string(),
        layer: layer(winner.layer),
        pack: winner.pack,
        package: winner.path,
        library,
        tiles,
        others,
        shadowed_by,
        shadows,
        interactions,
        events,
        trees: group.trees()?,
        constants: group.constants()?,
        strings: group.string_tables()?,
        files: group.files()?,
    })
}

/// The labels of what runs a tree: pie menu text read once per TTAB, from packages opened once
/// per request, and OBJf event names.
struct Labels {
    lang: u8,
    packages: HashMap<String, Package>,
    /// TTAB key → the menu text of each interaction.
    menus: HashMap<String, Vec<Option<String>>>,
}

impl Labels {
    fn new(lang: u8) -> Self {
        Self {
            lang,
            packages: HashMap::new(),
            menus: HashMap::new(),
        }
    }

    fn contents(&mut self, winner: &Winner) -> Result<Vec<u8>> {
        let package = match self.packages.entry(winner.path.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(crate::budget::open(std::path::Path::new(&winner.path))?)
            }
        };
        let entry = package
            .entries
            .get(winner.idx)
            .ok_or_else(|| anyhow::anyhow!("{} has no entry {}", winner.path, winner.idx))?;
        Ok(package.read(entry)?.into_owned())
    }

    fn menus(&mut self, index: &Index, key: &KeyQuery) -> Result<Vec<Option<String>>> {
        let ttas = KeyQuery {
            type_id: TypeId::TTAS,
            ..key.clone()
        };
        let (Some(ttab), Some(menu)) = (index.winner_of(key)?, index.winner_of(&ttas)?) else {
            return Ok(Vec::new());
        };
        let (Ok(ttab), Ok(menu)) = (
            Ttab::parse(&self.contents(&ttab)?),
            StrTable::parse(&self.contents(&menu)?),
        ) else {
            return Ok(Vec::new());
        };
        let TtabBody::Table(table) = &ttab.body else {
            return Ok(Vec::new());
        };
        Ok(table
            .interactions
            .iter()
            .map(|it| localized(&menu, self.lang, it.string_index as usize).0)
            .collect())
    }

    /// The pie menu text of interaction `site` of the TTAB at `key`, or the name of OBJf event
    /// `site`.
    fn label(&mut self, index: &Index, key: &KeyQuery, via: &str, site: u32) -> Result<Option<String>> {
        if via.starts_with("hook") {
            return Ok(Some(event_name(site as usize)));
        }
        let uri = key.to_string();
        if !self.menus.contains_key(&uri) {
            let menus = self.menus(index, key)?;
            self.menus.insert(uri.clone(), menus);
        }
        Ok(self.menus[&uri].get(site as usize).cloned().flatten())
    }
}

fn scope_class(groups: &Groups, scope: i64) -> api::Scope {
    if scope == GLOBAL {
        api::Scope::Global
    } else if groups.is_semiglobal(scope) {
        api::Scope::Semiglobal
    } else {
        api::Scope::Private
    }
}

/// The scope of the trees a call to `instance` reaches; `None` outside the tree instances.
fn call_scope(instance: u32) -> Option<api::Scope> {
    Scope::of_tree(instance).map(|s| match s {
        Scope::Private => api::Scope::Private,
        Scope::Semiglobal => api::Scope::Semiglobal,
        Scope::Global => api::Scope::Global,
    })
}

/// The tree that a call to `instance` reaches when the object in group `owner` runs it, for
/// calls that depend on the running object; `None` if that object has no such tree.
fn owned_call(index: &Index, groups: &Groups, owner: u32, instance: u32) -> Result<Option<KeyQuery>> {
    let group = match instance {
        0x1000..=0x1FFF => i64::from(owner),
        0x2000..=0x2710 => match groups.semiglobal_of(i64::from(owner)) {
            Some(g) => g,
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    let key = KeyQuery {
        type_id: TypeId::BHAV,
        group: GroupQuery::Group(u32::try_from(group).unwrap_or(u32::MAX)),
        instance,
        resource: None,
    };
    Ok(index.winner_of(&key)?.map(|_| key))
}

/// The tree at `key`, with at most `limit` callers and runs, labelled in `lang`; calls that
/// depend on the running object resolve against the object in group `owner` when given.
pub fn tree(
    index: &Index,
    groups: &Groups,
    key: KeyQuery,
    limit: usize,
    lang: u8,
    owner: Option<u32>,
) -> Result<api::Tree> {
    let Some(winner) = index.winner_of(&key)? else {
        bail!(NotFound(format!("{key} is not loaded")));
    };
    let bhav = Bhav::parse(&index.contents(&winner)?)?;
    let scope = key.scope();
    let class = scope_class(groups, scope);

    let mut objects = Vec::new();
    let mut library_of = None;
    match class {
        api::Scope::Private => {
            let group = Group::new(index, scope)?;
            for i in group.instances(TypeId::OBJD) {
                let key = group.key(TypeId::OBJD, i)?;
                objects.push(api::Named {
                    name: index.name_of(&key)?,
                    key: key.to_string(),
                });
            }
        }
        api::Scope::Semiglobal => library_of = Some(library(index, groups, scope)?),
        _ => {}
    }

    let (mut param_names, mut local_names) = (Vec::new(), Vec::new());
    let tprp = KeyQuery {
        type_id: TypeId::TPRP,
        ..key.clone()
    };
    if let Some(w) = index.winner_of(&tprp)?
        && let Ok(Tprp {
            body: TprpBody::Labels(labels),
            ..
        }) = Tprp::parse(&index.contents(&w)?)
    {
        let names = |l: &[Vec<u8>]| l.iter().map(|n| String::from_utf8_lossy(n).into_owned()).collect();
        param_names = names(&labels.params);
        local_names = names(&labels.locals);
    }

    let incoming = index.references_to_in(&key, groups)?;
    let mut labels = Labels::new(lang);
    let mut callers = Vec::new();
    let mut runs = Vec::new();
    let mut seen = HashSet::new();
    let mut more = 0;
    for r in incoming {
        if r.via == "call" {
            if !seen.insert(r.key.to_string()) {
                continue;
            }
        } else if !["action", "guard", "hook", "hook guard"].contains(&r.via.as_str()) {
            continue;
        }
        if callers.len() + runs.len() >= limit {
            more += 1;
            continue;
        }
        if r.via == "call" {
            callers.push(api::Named {
                key: r.key.to_string(),
                name: r.name,
            });
        } else {
            runs.push(api::Run {
                label: labels.label(index, &r.key, &r.via, r.site)?,
                key: r.key.to_string(),
                via: r.via,
                site: r.site,
            });
        }
    }

    let mut callees = Vec::new();
    let mut called = HashSet::new();
    for r in index.references_from_in(&key, groups)? {
        if r.via != "call" || !called.insert(r.instance) {
            continue;
        }
        let Some(scope) = call_scope(r.instance) else { continue };
        let target = match (r.targets.first(), owner) {
            (Some(t), _) => Some(t.clone()),
            (None, Some(o)) if r.depends_on_object => owned_call(index, groups, o, r.instance)?,
            _ => None,
        };
        let tree = match target {
            Some(t) => Some(api::Named {
                key: t.to_string(),
                name: index.name_of(&t)?,
            }),
            None => None,
        };
        callees.push(api::Callee {
            scope,
            instance: r.instance,
            tree,
            depends_on_object: r.depends_on_object,
        });
    }

    let copies = index.copies(&key)?.iter().filter(|c| c.role == Role::Live).count();
    Ok(api::Tree {
        uri: tree_uri(&key),
        name: index.name_of(&key)?,
        key: key.to_string(),
        scope: class,
        objects,
        library: library_of,
        args: u32::from(bhav.arg_count),
        locals: u32::from(bhav.local_count),
        nodes: bhav.nodes.len() as u32,
        param_names,
        local_names,
        layer: layer(winner.layer),
        pack: winner.pack,
        package: winner.path,
        copies: copies as u32,
        callers,
        runs,
        more,
        callees,
    })
}

/// Which way a call tree goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Callers,
    Callees,
}

/// Limits on a call tree.
#[derive(Debug, Clone, Copy)]
pub struct CallLimits {
    pub depth: u32,
    /// Children listed per node.
    pub breadth: usize,
    /// Nodes in the whole tree.
    pub nodes: usize,
}

impl Default for CallLimits {
    fn default() -> Self {
        Self {
            depth: 3,
            breadth: 50,
            nodes: 500,
        }
    }
}

struct Calls<'a> {
    index: &'a Index,
    labels: Labels,
    groups: &'a Groups,
    direction: Direction,
    limits: CallLimits,
    nodes: Vec<api::CallNode>,
    expanded: HashSet<String>,
    truncated: bool,
    more: u32,
    /// The object running the trees, which calls depending on it resolve against.
    owner: Option<u32>,
}

/// One child of a node: a tree to expand, or a leaf (an interaction, a hook, an unresolved
/// call).
struct Child {
    key: Option<KeyQuery>,
    name: Option<String>,
    via: String,
    label: Option<String>,
    expand: bool,
}

impl Calls<'_> {
    /// The children of `key`; without `labels` only to count them, so interactions get no menu
    /// text.
    fn children(&mut self, key: &KeyQuery, labels: bool) -> Result<Vec<Child>> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        if matches!(key.type_id, TypeId::OLUA | TypeId::GLUA) {
            self.script_children(key, &mut out)?;
            return Ok(out);
        }
        match self.direction {
            Direction::Callers => {
                for r in self.index.references_to_in(key, self.groups)? {
                    let tree = r.via == "call";
                    if !tree && !["action", "guard", "hook", "hook guard"].contains(&r.via.as_str()) {
                        continue;
                    }
                    if !seen.insert((r.key.to_string(), r.via.clone(), if tree { 0 } else { r.site })) {
                        continue;
                    }
                    let label = if tree || !labels {
                        None
                    } else {
                        self.labels.label(self.index, &r.key, &r.via, r.site)?
                    };
                    out.push(Child {
                        key: Some(r.key),
                        name: r.name,
                        via: r.via,
                        label,
                        expand: tree,
                    });
                }
            }
            Direction::Callees => {
                for r in self.index.references_from_in(key, self.groups)? {
                    // The script a Lua primitive runs.
                    if r.via == "script" {
                        if let Some(script) = r.targets.first()
                            && seen.insert((script.to_string(), String::new(), 0))
                        {
                            out.push(Child {
                                name: self.index.name_of(script)?,
                                key: Some(script.clone()),
                                via: r.via,
                                label: None,
                                expand: true,
                            });
                        }
                        continue;
                    }
                    if r.via != "call" || !seen.insert((String::new(), String::new(), r.instance)) {
                        continue;
                    }
                    let target = match (r.targets.first(), self.owner) {
                        (Some(t), _) => Some(t.clone()),
                        (None, Some(o)) if r.depends_on_object => owned_call(self.index, self.groups, o, r.instance)?,
                        _ => None,
                    };
                    let child = match target.as_ref() {
                        Some(t) => Child {
                            name: self.index.name_of(t)?,
                            key: Some(t.clone()),
                            via: r.via,
                            label: None,
                            expand: true,
                        },
                        None => Child {
                            key: None,
                            name: None,
                            via: r.via,
                            label: Some({
                                let scope = call_scope(r.instance).map_or("unknown", api::Scope::as_str);
                                if r.depends_on_object {
                                    format!("{scope} 0x{:04X} of the running object", r.instance)
                                } else {
                                    format!("{scope} 0x{:04X}, not loaded", r.instance)
                                }
                            }),
                            expand: false,
                        },
                    };
                    out.push(child);
                }
            }
        }
        Ok(out)
    }

    /// The children of a Lua script: the scripts and trees running it, or the scripts it uses and
    /// the engine functions it calls.
    fn script_children(&mut self, key: &KeyQuery, out: &mut Vec<Child>) -> Result<()> {
        let mut seen = HashSet::new();
        match self.direction {
            Direction::Callers => {
                for r in self.index.references_to_in(key, self.groups)? {
                    if !["global", "lua"].contains(&r.via.as_str()) || !seen.insert((r.key.to_string(), r.via.clone()))
                    {
                        continue;
                    }
                    out.push(Child {
                        key: Some(r.key),
                        name: r.name,
                        via: r.via,
                        label: None,
                        expand: true,
                    });
                }
            }
            Direction::Callees => {
                for r in self.index.references_from_in(key, self.groups)? {
                    match r.via.as_str() {
                        "global" => {
                            for t in r.targets {
                                if seen.insert((t.to_string(), String::new())) {
                                    out.push(Child {
                                        name: self.index.name_of(&t)?,
                                        key: Some(t),
                                        via: r.via.clone(),
                                        label: None,
                                        expand: true,
                                    });
                                }
                            }
                        }
                        "call" => {
                            let Some(label) = r.symbol.as_deref().and_then(crate::lua::engine_function) else {
                                continue;
                            };
                            if seen.insert((String::new(), label.clone())) {
                                out.push(Child {
                                    key: None,
                                    name: None,
                                    via: r.via,
                                    label: Some(label),
                                    expand: false,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// Lists the children of `key` at `depth`, recursing into trees; children left out are
    /// counted on `parent` (the root's on `self.more`).
    fn walk(&mut self, key: &KeyQuery, depth: u32, parent: Option<usize>) -> Result<()> {
        let children = self.children(key, true)?;
        let total = children.len();
        let mut listed = 0;
        for child in children {
            if listed == self.limits.breadth {
                break;
            }
            if self.nodes.len() >= self.limits.nodes {
                self.truncated = true;
                break;
            }
            listed += 1;
            let uri = child.key.as_ref().map(ToString::to_string);
            let repeat = child.expand && uri.as_ref().is_some_and(|u| self.expanded.contains(u));
            self.nodes.push(api::CallNode {
                depth,
                key: uri.clone(),
                name: child.name,
                via: child.via,
                label: child.label,
                repeat,
                more: 0,
            });
            let at = self.nodes.len() - 1;
            if child.expand
                && !repeat
                && let (Some(uri), Some(key)) = (uri, child.key)
            {
                self.expanded.insert(uri);
                if depth < self.limits.depth {
                    self.walk(&key, depth + 1, Some(at))?;
                } else {
                    self.nodes[at].more = self.children(&key, false)?.len() as u32;
                }
            }
        }
        let left = (total - listed) as u32;
        match parent {
            Some(p) => self.nodes[p].more += left,
            None => self.more += left,
        }
        Ok(())
    }
}

/// The callers or callees of the tree at `key`, to the limits' depth. Callers include the
/// interactions and OBJf hooks running each tree, as leaves. Callees that depend on the running
/// object resolve against the object in group `owner` when given.
pub fn calls(
    index: &Index,
    groups: &Groups,
    key: &str,
    direction: Direction,
    limits: CallLimits,
    lang: u8,
    owner: Option<u32>,
) -> Result<api::CallTree> {
    let key = match Address::parse(key)? {
        Address::Tree(key) => key,
        Address::Lua(address) => script_key(index, address)?,
        _ => bail!(BadRequest(format!("{key} is not a tree or a Lua script"))),
    };
    if index.winner_of(&key)?.is_none() {
        bail!(NotFound(format!("{key} is not loaded")));
    }
    let mut calls = Calls {
        index,
        labels: Labels::new(lang),
        groups,
        direction,
        limits,
        nodes: Vec::new(),
        expanded: HashSet::from([key.to_string()]),
        truncated: false,
        more: 0,
        owner,
    };
    calls.walk(&key, 1, None)?;
    Ok(api::CallTree {
        name: index.name_of(&key)?,
        key: key.to_string(),
        direction: match direction {
            Direction::Callers => "callers",
            Direction::Callees => "callees",
        }
        .to_owned(),
        nodes: calls.nodes,
        more: calls.more,
        truncated: calls.truncated,
    })
}

/// What `resolve` answers: an entity's summary, or a resource's. It serializes as the summary
/// itself, the type the object, tree and library routes return.
#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Resolved {
    Object(Box<api::Object>),
    Tree(Box<api::Tree>),
    Library(Box<api::LibraryEntity>),
    Resource(api::Summary),
}

/// The entity or resource a URI names, with strings in `lang`; a tree for the object in group
/// `owner`, or for all its users without one.
pub fn resolve(
    index: &Index,
    groups: &Groups,
    uri: &str,
    limit: usize,
    lang: u8,
    owner: Option<u32>,
) -> Result<Resolved> {
    Ok(match Address::parse(uri)? {
        Address::Object(a) => Resolved::Object(Box::new(object(index, groups, a, lang)?)),
        Address::Tree(key) => Resolved::Tree(Box::new(tree(index, groups, key, limit, lang, owner)?)),
        Address::Library(group) => Resolved::Library(Box::new(library_entity(index, groups, group, lang)?)),
        Address::Lua(address) => Resolved::Resource(summary(index, groups, &script_key(index, address)?)?),
        Address::Resource(key) => Resolved::Resource(summary(index, groups, &key)?),
    })
}

fn summary(index: &Index, groups: &Groups, key: &KeyQuery) -> Result<api::Summary> {
    let Some(winner) = index.winner_of(key)? else {
        bail!(NotFound(format!("{key} is not loaded")));
    };
    let copies = index.copies(key)?.iter().filter(|c| c.role == Role::Live).count();
    Ok(api::Summary {
        key: key.to_string(),
        name: index.name_of(key)?,
        type_name: key.type_id.name(),
        layer: layer(winner.layer),
        pack: winner.pack,
        package: winner.path,
        copies: copies as u32,
        refers_to: index.references_from_in(key, groups)?.len() as u32,
        referred_to_by: index.references_to_in(key, groups)?.len() as u32,
    })
}

impl Resolved {
    pub fn text(&self) -> String {
        match self {
            Self::Object(o) => crate::text::object(o),
            Self::Tree(t) => crate::text::tree(t),
            Self::Library(l) => crate::text::library_entity(l),
            Self::Resource(s) => crate::text::summary(s),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
    use plumb_core::hash::group_hash;
    use plumb_db::scan::{Found, Role as ScanRole};
    use simantics_asm::forms;

    use super::*;

    #[test]
    fn reads_who_may_use_an_interaction() {
        // 0x44 to 0x51 store the children and adults bits inverted; 0x53 doesn't.
        assert_eq!(who(0x4F, 0x0000, 0), ["adults", "children"]);
        assert_eq!(who(0x4F, 0x0870, 0), ["teens"]);
        assert_eq!(who(0x4F, 0x2010, 0), ["adults", "adult_cats"]);
        assert_eq!(who(0x53, 0x2000, 0), ["adult_cats"]);
        assert_eq!(who(0x3F, 0x0000, 0), Vec::<String>::new());
        assert_eq!(who(0x54, 0x0000, 0), Vec::<String>::new());
        assert_eq!(
            who(0x54, 0x0C50, 0x0001),
            ["adults", "children", "teens", "elders", "babies"]
        );
        assert_eq!(who(0x54, 0x2000, 0x0A00), ["adult_cats", "elder_cats", "kittens"]);
    }

    const OBJECT: u32 = 0x7F00_0001;

    fn bhav(instance: u32, name: &str, body: &str) -> Vec<u8> {
        let src = format!("bhav 0x{instance:04X} \"{name}\" {{\n{body}\n}}");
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

    #[test]
    fn builds_objects_trees_and_call_trees() {
        let dir = std::env::temp_dir().join(format!("plumb-server-entity-{}", std::process::id()));
        let semiglobal = group_hash(b"Thing Globals");
        let key = |type_id, group, instance| ResourceKey::new(type_id, group, instance, 0);
        let strings = |text: &str| forms::str::from_toml(text).unwrap();
        let (objd, _) = forms::objd::from_toml(
            "name = \"Thing - Main\"\nguid = 0xAABBCCDD\nprice = 120\ninteraction_table_id = 0x80\ncatalog_strings_id = 0x7D0\n",
        )
        .unwrap();
        let game = dir.join("game/objects.package");
        package(
            &game,
            &[
                (key(TypeId::OBJD, OBJECT, 0x41A7), objd),
                (
                    key(TypeId::GLOB, OBJECT, 0x1),
                    plumb_resources::Glob {
                        filename: [0; 64],
                        name: plumb_resources::glob::GlobName::Pascal {
                            name: b"Thing Globals".to_vec(),
                            filler_len: 0,
                        },
                    }
                    .to_bytes(),
                ),
                (
                    key(TypeId::CTSS, OBJECT, 0x7D0),
                    strings(
                        "en-us = [\"Thing\", \"A fine thing.\"]
fi = [\"Juttu\", \"A fine thing.\"]",
                    ),
                ),
                (
                    key(TypeId::TTAS, OBJECT, 0x80),
                    strings(
                        "en-us = [\"Use\"]
fi = [\"Käytä\"]",
                    ),
                ),
                (
                    key(TypeId::TTAB, OBJECT, 0x80),
                    forms::ttab::from_toml(
                        "format = 0x44\n[[interaction]]\naction = 0x1001\nguard = 0x2000\nstring = 0\n",
                    )
                    .unwrap(),
                ),
                (
                    key(TypeId::OBJF, OBJECT, 0x41A7),
                    forms::objf::from_toml("main = 0x1000\n").unwrap(),
                ),
                (
                    key(TypeId::BHAV, OBJECT, 0x1000),
                    bhav(
                        0x1000,
                        "Main",
                        "    call private 0x1001 ()\n    call semiglobal 0x2000 () -> true",
                    ),
                ),
                (
                    key(TypeId::BHAV, OBJECT, 0x1001),
                    bhav(0x1001, "Use", "    temp[0] = 1 -> true"),
                ),
                (
                    key(TypeId::BHAV, semiglobal, 0x2000),
                    bhav(0x2000, "Use - TEST", "    call private 0x1001 () -> true"),
                ),
            ],
        );
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index
            .update(&[Found {
                path: game.clone(),
                pack: "Base",
                pack_order: 0,
                rel: "Res/Objects/objects.package".to_owned(),
                role: ScanRole::Live,
                position: Some(0),
            }])
            .unwrap();
        index.derive(&[11]).unwrap();

        let groups = index.groups().unwrap();
        let fi = object(&index, &groups, ObjectAddress::Guid(0xAABB_CCDD), 11).unwrap();
        assert_eq!(
            (fi.name.as_deref(), fi.name_en.as_deref()),
            (Some("Juttu"), Some("Thing"))
        );
        assert_eq!(
            (fi.description.as_deref(), fi.description_en.as_deref()),
            (Some("A fine thing."), None)
        );
        let menu = &fi.interactions[0];
        assert_eq!(
            (menu.menu.as_deref(), menu.menu_en.as_deref()),
            (Some("Käytä"), Some("Use"))
        );
        let page = crate::catalog::objects(
            &crate::catalog::Catalog::read(&index).unwrap(),
            "",
            crate::catalog::Sort::Name,
            false,
            0,
            10,
            11,
        );
        assert_eq!(
            (page.items[0].name.as_str(), page.items[0].name_en.as_deref()),
            ("Juttu", Some("Thing"))
        );
        let hits = index.search("juttu", 10, 11).unwrap();
        assert_eq!((hits.len(), hits[0].language), (1, Some(11)));
        assert!(index.search("juttu", 10, 1).unwrap().is_empty());
        let found = crate::workspace::search(&index, &index.groups().unwrap(), "juttu", 10, 11).unwrap();
        let catalog_hits: Vec<(&str, &str, Option<&str>)> = found
            .iter()
            .filter(|h| h.kind == api::SearchKind::Catalog)
            .map(|h| (h.key.as_str(), h.text.as_str(), h.language.as_deref()))
            .collect();
        assert_eq!(catalog_hits, [("plumb:OBJD/7F000001/41A7", "Juttu", Some("fi"))]);

        let o = object(&index, &groups, ObjectAddress::Guid(0xAABB_CCDD), 1).unwrap();
        assert_eq!(o.name_en, None);
        assert_eq!((o.name.as_deref(), o.price), (Some("Thing"), 120));
        assert_eq!(o.library.as_ref().unwrap().name.as_deref(), Some("Thing Globals"));
        let it = &o.interactions[0];
        assert_eq!(it.menu.as_deref(), Some("Use"));
        assert_eq!(it.action.tree.as_ref().unwrap().key, "plumb:BHAV/7F000001/1001");
        assert_eq!(
            it.guard.as_ref().unwrap().tree.as_ref().unwrap().key,
            format!("plumb:BHAV/{semiglobal:08X}/2000")
        );
        assert_eq!((o.events[0].event.as_str(), o.trees.len()), ("main", 2));

        let t = tree_of(&index, "plumb:tree/7F000001/1001");
        assert_eq!(t.scope, api::Scope::Private);
        assert_eq!(t.callers[0].key, "plumb:BHAV/7F000001/1000");
        let runs: Vec<(&str, Option<&str>)> = t.runs.iter().map(|r| (r.via.as_str(), r.label.as_deref())).collect();
        assert_eq!(runs, [("action", Some("Use"))]);
        let shared = tree_of(&index, &format!("BHAV/{semiglobal:08X}/2000"));
        assert_eq!(shared.scope, api::Scope::Semiglobal);
        assert!(shared.callees[0].depends_on_object);
        assert!(shared.callees[0].tree.is_none());
        let Ok(Address::Tree(key)) = Address::parse(&format!("BHAV/{semiglobal:08X}/2000")) else {
            panic!("not a tree address")
        };
        let owned = tree(&index, &groups, key, 50, 1, Some(0x7F00_0001)).unwrap();
        assert_eq!(
            owned.callees[0].tree.as_ref().map(|t| t.key.as_str()),
            Some("plumb:BHAV/7F000001/1001")
        );

        let Ok(Address::Library(group)) = Address::parse(&format!("plumb:library/{semiglobal:08X}")) else {
            panic!("not a library address")
        };
        let lib = library_entity(&index, &groups, group, 1).unwrap();
        assert_eq!(lib.users[0].key, "plumb:OBJD/7F000001/41A7");
        assert_eq!(lib.trees[0].name.as_deref(), Some("Use - TEST"));

        let catalog = crate::catalog::Catalog::read(&index).unwrap();
        let trees = crate::workspace::tree_counts(&index).unwrap();
        let libraries = crate::catalog::libraries(&catalog, &trees);
        let listed: Vec<(&str, Option<&str>, u32, u32)> = libraries
            .iter()
            .map(|l| (l.key.as_str(), l.name.as_deref(), l.trees, l.users))
            .collect();
        let lib_key = format!("plumb:library/{semiglobal:08X}");
        assert_eq!(
            listed,
            [
                ("plumb:library/7FD46CD0", None, 0, 1),
                (lib_key.as_str(), Some("Thing Globals"), 1, 1)
            ]
        );
        let filter = crate::catalog::Filter {
            category: "",
            library: Some(crate::catalog::parse_library(&lib_key).unwrap()),
        };
        let using = crate::catalog::objects_in(&catalog, filter, crate::catalog::Sort::Name, false, 0, 10, 1);
        assert_eq!(using.items[0].key, "plumb:OBJD/7F000001/41A7");
        let filter = crate::catalog::Filter {
            library: Some(0x7F00_0001),
            ..filter
        };
        let none = crate::catalog::objects_in(&catalog, filter, crate::catalog::Sort::Name, false, 0, 10, 1);
        assert_eq!(none.total, 0);

        let types = crate::workspace::types(&index).unwrap();
        let bhavs = types.iter().find(|t| t.type_name == "BHAV").unwrap();
        assert_eq!(bhavs.count, 3);
        let page = crate::workspace::resources(&index, TypeId::BHAV, 1, 1).unwrap();
        assert_eq!((page.total, page.items.len()), (3, 1));
        assert_eq!(page.items[0].key, "plumb:BHAV/7F000001/1001");
        assert_eq!(page.items[0].name.as_deref(), Some("Use"));

        let trees = |offset| {
            crate::workspace::search_kind(&index, &groups, "use", api::SearchKind::Tree, offset, 1, 1).unwrap()
        };
        let (first, second) = (trees(0), trees(1));
        assert_eq!((first.hits.len(), first.has_more), (1, true));
        assert_eq!((second.hits.len(), second.has_more), (1, false));
        assert_ne!(first.hits[0].key, second.hits[0].key);
        let catalog_names =
            crate::workspace::search_kind(&index, &groups, "juttu", api::SearchKind::Catalog, 0, 5, 11).unwrap();
        assert_eq!(catalog_names.hits[0].key, "plumb:OBJD/7F000001/41A7");

        let callers = calls(
            &index,
            &groups,
            "BHAV/7F000001/1001",
            Direction::Callers,
            CallLimits::default(),
            1,
            None,
        )
        .unwrap();
        let lines: Vec<(u32, Option<&str>, &str, bool)> = callers
            .nodes
            .iter()
            .map(|n| (n.depth, n.key.as_deref(), n.via.as_str(), n.repeat))
            .collect();
        let shared_key = format!("plumb:BHAV/{semiglobal:08X}/2000");
        assert_eq!(
            lines,
            [
                (1, Some("plumb:TTAB/7F000001/80"), "action", false),
                (1, Some("plumb:BHAV/7F000001/1000"), "call", false),
                (2, Some("plumb:OBJf/7F000001/41A7"), "hook", false),
                (1, Some(shared_key.as_str()), "call", false),
                (2, Some("plumb:TTAB/7F000001/80"), "guard", false),
                (2, Some("plumb:BHAV/7F000001/1000"), "call", true),
            ]
        );
        drop(index);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn tree_of(index: &Index, uri: &str) -> api::Tree {
        let Ok(Address::Tree(key)) = Address::parse(uri) else {
            panic!("{uri} is not a tree")
        };
        tree(index, &index.groups().unwrap(), key, 50, 1, None).unwrap()
    }

    fn lua_script(name: &str, constants: Vec<lua50::Constant>, code: Vec<lua50::Instruction>) -> Vec<u8> {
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
        plumb_resources::Olua {
            version: 0,
            name: name.as_bytes().to_vec(),
            chunk: chunk.write(),
        }
        .to_bytes()
    }

    /// Scripts are entities of their own: callers lists the scripts reading what one defines, and
    /// the trees running them as trees.
    #[test]
    fn follows_calls_through_lua_scripts() {
        use lua50::{Constant, Instruction, OpCode};
        let dir = std::env::temp_dir().join(format!("plumb-server-lua-calls-{}", std::process::id()));
        let k = |s: &str| Constant::Str(s.into());
        let key = |type_id, group, instance| ResourceKey::new(type_id, group, instance, 0);
        let scripts = dir.join("game/objectscripts.package");
        package(
            &scripts,
            &[
                (
                    key(TypeId::GLUA, 0xFFFF_FFFF, 0xFF00_0001),
                    lua_script(
                        "Tuning",
                        vec![k("Tuning")],
                        vec![
                            Instruction::abc(OpCode::NewTable, 0, 0, 0),
                            Instruction::abx(OpCode::SetGlobal, 0, 0),
                            Instruction::abc(OpCode::Return, 0, 1, 0),
                        ],
                    ),
                ),
                (
                    key(TypeId::OLUA, 0xFFFF_FFFF, 0xFF00_0002),
                    lua_script(
                        "LotValue",
                        vec![k("Tuning"), k("rate"), k("GetTemp"), Constant::Number(3.0)],
                        vec![
                            Instruction::abx(OpCode::GetGlobal, 0, 0),
                            Instruction::abc(OpCode::GetTable, 0, 0, 250 + 1),
                            Instruction::abx(OpCode::GetGlobal, 1, 2),
                            Instruction::abx(OpCode::LoadK, 2, 3),
                            Instruction::abc(OpCode::Call, 1, 2, 2),
                            Instruction::abc(OpCode::Return, 0, 2, 0),
                        ],
                    ),
                ),
            ],
        );
        let objects = dir.join("game/objects.package");
        let table = plumb_resources::StrTable {
            filename: [0; 64],
            format: plumb_resources::str::StrFormat::LanguageCoded,
            entries: vec![plumb_resources::str::StrEntry {
                language: 1,
                value: b"LotValue".to_vec(),
                description: Vec::new(),
            }],
            trailing: Vec::new(),
        };
        package(
            &objects,
            &[
                (key(TypeId::STR, OBJECT, 0x130), table.to_bytes()),
                (
                    key(TypeId::BHAV, OBJECT, 0x1000),
                    bhav(
                        0x1000,
                        "Price",
                        "    lua(script: 0, table: 0x130, in_objlua, private_strings) -> true",
                    ),
                ),
            ],
        );
        // A mod's copy of the script never loads.
        let modded = dir.join("user/mod.package");
        package(
            &modded,
            &[(
                key(TypeId::OLUA, 0xFFFF_FFFF, 0xFF00_0002),
                lua_script("LotValue", vec![], vec![Instruction::abc(OpCode::Return, 0, 1, 0)]),
            )],
        );
        let found = |path: &Path, pack, position| Found {
            path: path.to_owned(),
            pack,
            pack_order: 0,
            rel: "Res/Objects/x.package".to_owned(),
            role: ScanRole::Live,
            position: Some(position),
        };
        let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
        index
            .update(&[found(&scripts, "Base", 0), found(&objects, "Base", 1)])
            .unwrap();
        index.derive(&[]).unwrap();
        let groups = index.groups().unwrap();
        let tree = |uri: &str, direction| {
            let t = calls(&index, &groups, uri, direction, CallLimits::default(), 1, None).unwrap();
            t.nodes
                .iter()
                .map(|n| (n.depth, n.key.clone(), n.via.clone(), n.label.clone()))
                .collect::<Vec<_>>()
        };
        let lot = "plumb:OLUA/local:objectscripts/FF000002".to_owned();
        assert_eq!(
            tree("plumb:lua/Tuning", Direction::Callers),
            [
                (1, Some(lot.clone()), "global".to_owned(), None),
                (2, Some("plumb:BHAV/7F000001/1000".to_owned()), "lua".to_owned(), None),
            ]
        );
        assert_eq!(
            tree("BHAV/7F000001/1000", Direction::Callees),
            [
                (1, Some(lot.clone()), "script".to_owned(), None),
                (
                    2,
                    Some("plumb:GLUA/local:objectscripts/FF000001".to_owned()),
                    "global".to_owned(),
                    None
                ),
                (2, None, "call".to_owned(), Some("GetTemp".to_owned())),
            ]
        );

        let refs = crate::workspace::references(&index, &groups, "plumb:lua/Tuning", 10).unwrap();
        assert_eq!(refs.key, "plumb:GLUA/local:objectscripts/FF000001");
        assert_eq!(refs.note, None);
        assert_eq!(refs.incoming.len(), 1);
        assert_eq!(refs.incoming[0].symbol.as_deref(), Some("Tuning"));
        assert!(crate::text::references(&refs).contains("Referred to by 1:"));
        let lot_refs = crate::workspace::references(&index, &groups, "plumb:lua/LotValue", 10).unwrap();
        let text = crate::text::references(&lot_refs);
        assert!(
            text.contains("Tuning → plumb:GLUA/local:objectscripts/FF000001"),
            "{text}"
        );
        assert!(text.contains("engine GetTemp"), "{text}");
        assert!(text.contains("GetTemp slot 3"), "{text}");
        assert!(text.contains("\"Price\" node 0 lua [0]"), "{text}");
        let Resolved::Resource(summary) = resolve(&index, &groups, "plumb:lua/LotValue", 10, 1, None).unwrap() else {
            panic!("a script resolves to a resource summary")
        };
        assert_eq!((summary.key, summary.referred_to_by), (lot, 1));
        assert!(
            calls(
                &index,
                &groups,
                "plumb:lua/Nothing",
                Direction::Callers,
                CallLimits::default(),
                1,
                None
            )
            .is_err()
        );

        // On top of the user layer, a mod's script is still no part of it, and says so.
        drop(index);
        let mut user = Index::open_writer(&dir.join("user.db")).unwrap();
        user.attach_game(&dir.join("game.db")).unwrap();
        user.update(&[found(&modded, plumb_db::scan::USER_PACK, 0)]).unwrap();
        user.derive(&[]).unwrap();
        let groups = user.groups().unwrap();
        let tree = calls(
            &user,
            &groups,
            "plumb:lua/Tuning",
            Direction::Callers,
            CallLimits::default(),
            1,
            None,
        )
        .unwrap();
        assert_eq!(
            tree.nodes[0].key.as_deref(),
            Some("plumb:OLUA/local:objectscripts/FF000002")
        );
        let refs = crate::workspace::references(&user, &groups, "plumb:OLUA/local:mod/FF000002", 10).unwrap();
        assert_eq!(refs.note.as_deref(), Some(crate::lua::NO_EFFECT_NOTE));
        let read = crate::workspace::read_copy(&user, &groups, "plumb:OLUA/local:mod/FF000002", None).unwrap();
        assert!(read.note.unwrap().ends_with(crate::lua::NO_EFFECT_NOTE));
        let read = crate::workspace::read_copy(&user, &groups, "plumb:lua/LotValue", None).unwrap();
        assert_eq!(read.key, "plumb:OLUA/local:objectscripts/FF000002");
        assert!(read.text.unwrap().starts_with("OLUA LotValue"));
        drop(user);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
