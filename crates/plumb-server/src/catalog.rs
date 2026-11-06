//! The catalog: loaded objects by Buy and Build mode category, as the OBJD sort fields place
//! them ([format notes](../../../docs/formats/objd.md#catalog-categories)). Multi-tile objects
//! are listed once, by their master OBJD, and objects sharing a GUID once, by the copy loaded
//! last.

use std::cmp::{Ordering, Reverse};
use std::collections::{HashMap, HashSet};

use anyhow::Result;
use plumb_api as api;
use plumb_db::{Groups, Index, Layer, ObjectRow};

use crate::workspace::layer;

const PRICE: usize = plumb_resources::objd::field::PRICE;
const FUNCTION_SORT: usize = 0x28;
const BUILD_MODE_TYPE: usize = 0x45;
const BUILD_MODE_SUBSORT: usize = 0x4A;
const FUNCTION_SUB_SORT: usize = 0x5E;
const RATINGS: [(usize, &str); 9] = [
    (0x52, "hunger"),
    (0x53, "comfort"),
    (0x54, "hygiene"),
    (0x55, "bladder"),
    (0x56, "energy"),
    (0x57, "fun"),
    (0x58, "environment"),
    (0x67, "scratch"),
    (0x68, "chew"),
];

/// A category: its bit in the mode's sort field, path segment, name and subcategories by bit.
type Table = (
    u16,
    &'static str,
    &'static str,
    &'static [(u16, &'static str, &'static str)],
);

const MISC: (u16, &str, &str) = (0x80, "misc", "Miscellaneous");

/// Buy mode: bit n of `function_sort_flags`, subcategories in `function_sub_sort`.
const BUY: &[Table] = &[
    (
        0x001,
        "seating",
        "Seating",
        &[
            (0x01, "dining-room-chairs", "Dining room chairs"),
            (0x02, "living-room-chairs", "Living room chairs"),
            (0x04, "sofas", "Sofas and loveseats"),
            (0x08, "beds", "Beds"),
            (0x10, "recreation", "Recreation"),
            MISC,
        ],
    ),
    (
        0x002,
        "surfaces",
        "Surfaces",
        &[
            (0x01, "counters", "Counters"),
            (0x02, "tables", "Tables"),
            (0x04, "end-tables", "End tables"),
            (0x08, "desks", "Desks"),
            (0x10, "coffee-tables", "Coffee tables"),
            (0x20, "business", "Business"),
            MISC,
        ],
    ),
    (
        0x004,
        "appliances",
        "Appliances",
        &[
            (0x01, "cooking", "Cooking"),
            (0x02, "refrigerators", "Refrigerators"),
            (0x04, "small", "Small appliances"),
            (0x08, "large", "Large appliances"),
            MISC,
        ],
    ),
    (
        0x008,
        "electronics",
        "Electronics",
        &[
            (0x01, "entertainment", "Entertainment"),
            (0x02, "tvs-and-computers", "TVs and computers"),
            (0x04, "audio", "Audio"),
            (0x08, "small", "Small electronics"),
            MISC,
        ],
    ),
    (
        0x010,
        "plumbing",
        "Plumbing",
        &[
            (0x01, "toilets", "Toilets"),
            (0x02, "showers-and-tubs", "Showers and tubs"),
            (0x04, "sinks", "Sinks"),
            (0x08, "hot-tubs", "Hot tubs"),
            MISC,
        ],
    ),
    (
        0x020,
        "decorative",
        "Decorative",
        &[
            (0x01, "wall", "Wall decorations"),
            (0x02, "sculptures", "Sculptures"),
            (0x04, "rugs", "Rugs"),
            (0x08, "plants", "Plants"),
            (0x10, "mirrors", "Mirrors"),
            (0x20, "curtains", "Curtains"),
            MISC,
        ],
    ),
    (
        0x040,
        "general",
        "Miscellaneous",
        &[
            (0x02, "dressers", "Dressers"),
            (0x08, "party", "Party"),
            (0x10, "children", "Children"),
            (0x20, "cars", "Cars"),
            (0x40, "pets", "Pets"),
            MISC,
        ],
    ),
    (
        0x080,
        "lighting",
        "Lighting",
        &[
            (0x01, "table-lamps", "Table lamps"),
            (0x02, "floor-lamps", "Floor lamps"),
            (0x04, "wall-lamps", "Wall lamps"),
            (0x08, "ceiling-lamps", "Ceiling lamps"),
            (0x10, "outdoor", "Outdoor"),
            MISC,
        ],
    ),
    (
        0x100,
        "hobbies",
        "Hobbies",
        &[
            (0x01, "creative", "Creative"),
            (0x02, "knowledge", "Knowledge"),
            (0x04, "exercise", "Exercise"),
            (0x08, "recreation", "Recreation"),
            MISC,
        ],
    ),
    (0x400, "aspiration-rewards", "Aspiration rewards", &[]),
    (0x800, "career-rewards", "Career rewards", &[]),
];

/// Build mode: `build_mode_type`, subcategories in `build_mode_subsort`.
const BUILD: &[Table] = &[
    (
        0x8,
        "doors-and-windows",
        "Doors and windows",
        &[
            (0x001, "doors", "Doors"),
            (0x002, "multi-story-windows", "Multi-story windows"),
            (0x004, "windows", "Windows"),
            (0x008, "gates", "Gates"),
            (0x010, "arches", "Arches"),
            (0x100, "multi-story-doors", "Multi-story doors"),
        ],
    ),
    (
        0x4,
        "garden",
        "Garden",
        &[
            (0x01, "trees", "Trees"),
            (0x02, "shrubs", "Shrubs"),
            (0x04, "flowers", "Flowers"),
            (0x10, "gardening", "Gardening"),
        ],
    ),
    (
        0x1,
        "architecture",
        "Architecture",
        &[
            (0x0008, "columns", "Columns"),
            (0x0020, "stairs", "Staircases"),
            (0x0040, "pool", "Pool"),
            (0x0100, "multi-story-columns", "Multi-story columns"),
            (0x0200, "connected-columns", "Connected columns"),
            (0x0400, "garage", "Garage"),
            (0x0800, "elevators", "Elevators"),
            (0x1000, "detail", "Architectural detail"),
        ],
    ),
];

const MODES: [(&str, &str, &[Table], usize, usize); 2] = [
    ("buy", "Buy mode", BUY, FUNCTION_SORT, FUNCTION_SUB_SORT),
    ("build", "Build mode", BUILD, BUILD_MODE_TYPE, BUILD_MODE_SUBSORT),
];

const NONE: &str = "none";

/// What listings are computed from, read once per index update.
pub struct Catalog {
    objects: Vec<ObjectRow>,
    /// Language → objects with a catalog name or description translated into it.
    pub translated: HashMap<u8, u32>,
    groups: Groups,
    libraries: HashMap<i64, String>,
}

impl Catalog {
    pub fn read(index: &Index) -> Result<Self> {
        let objects = one_per_guid(index.objects()?.into_iter().filter(|r| !is_tile(r)).collect());
        let mut translated = HashMap::new();
        for row in &objects {
            for (lang, ..) in &row.translations {
                *translated.entry(*lang).or_insert(0) += 1;
            }
        }
        Ok(Self {
            objects,
            translated,
            groups: index.groups()?,
            libraries: index.semiglobal_names()?,
        })
    }
}

impl Catalog {
    /// The number of objects listed.
    pub fn count(&self) -> usize {
        self.objects.len()
    }

    /// Each object's name by GUID: its US English catalog name, else its OBJD name.
    pub fn names_by_guid(&self) -> HashMap<u32, String> {
        self.objects
            .iter()
            .filter_map(|row| {
                let name = row
                    .catalog_name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .or_else(|| row.name.clone())?;
                Some((guid(row), name))
            })
            .filter(|(guid, _)| *guid != 0)
            .collect()
    }
}

fn guid(row: &ObjectRow) -> u32 {
    plumb_resources::objd::guid_of(&row.fields).unwrap_or(0)
}

/// The game finds objects by GUID, so of the OBJDs sharing one only the copy loaded last is
/// used, and an object in the final pack's `Res/Overrides` replaces one already defined, even by
/// user content, and defines none of its own
/// ([format notes](../../../docs/formats/objd.md#objects-sharing-a-guid)).
fn one_per_guid(mut rows: Vec<ObjectRow>) -> Vec<ObjectRow> {
    let defined: HashSet<u32> = rows.iter().filter(|r| !is_override(r)).map(guid).collect();
    rows.retain(|r| !is_override(r) || defined.contains(&guid(r)));
    rows.sort_by_key(|r| (!is_override(r), r.layer != Layer::User, Reverse(r.position), r.idx));
    let mut seen = HashSet::new();
    rows.retain(|r| guid(r) == 0 || seen.insert(guid(r)));
    rows.sort_by_key(|r| (r.scope, r.key.instance));
    rows
}

/// Whether an OBJD comes from the final pack's `Res/Overrides` folder, which the game reads
/// after every other object definition.
fn is_override(row: &ObjectRow) -> bool {
    row.layer == Layer::Game && row.path.replace('\\', "/").to_lowercase().contains("/res/overrides/")
}

fn is_tile(row: &ObjectRow) -> bool {
    plumb_resources::objd::is_secondary_tile(&row.fields)
}

/// The path segments and names of the category an OBJD with `fields` is listed under, outermost first; empty
/// outside the catalog.
fn category(fields: &[u16]) -> Vec<(String, String)> {
    for (mode, mode_name, tables, sort, sub_sort) in MODES {
        let bits = field(fields, sort);
        if bits == 0 || bits == 0xFFFF {
            continue;
        }
        let mut out = vec![(mode.to_owned(), mode_name.to_owned())];
        let sub_bits = field(fields, sub_sort);
        match tables.iter().find(|t| t.0 == bits) {
            Some((_, slug, name, subs)) => {
                out.push(((*slug).to_owned(), (*name).to_owned()));
                if sub_bits != 0 {
                    out.push(match subs.iter().find(|s| s.0 == sub_bits) {
                        Some((_, slug, name)) => ((*slug).to_owned(), (*name).to_owned()),
                        None => (format!("bit-{sub_bits:x}"), format!("Unnamed 0x{sub_bits:X}")),
                    });
                }
            }
            None => out.push((format!("bit-{bits:x}"), format!("Unnamed 0x{bits:X}"))),
        }
        return out;
    }
    Vec::new()
}

fn field(fields: &[u16], index: usize) -> u16 {
    fields.get(index).copied().unwrap_or(0)
}

/// The category path of an OBJD with `fields`; `none` outside the catalog.
pub fn category_path(fields: &[u16]) -> String {
    path(&category(fields))
}

/// The nonzero needs ratings of an OBJD with `fields`, in the catalog's order.
pub fn ratings(fields: &[u16]) -> Vec<api::Rating> {
    RATINGS
        .iter()
        .filter_map(|&(index, need)| {
            let value = field(fields, index) as i16;
            (value != 0).then(|| api::Rating {
                need: need.to_owned(),
                value: i32::from(value),
            })
        })
        .collect()
}

fn path(segments: &[(String, String)]) -> String {
    if segments.is_empty() {
        return NONE.to_owned();
    }
    segments.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join("/")
}

/// The catalog's categories with their object counts: Buy mode, Build mode, then objects outside
/// the catalog.
pub fn categories(catalog: &Catalog) -> Vec<api::Category> {
    let mut roots: Vec<api::Category> = MODES
        .iter()
        .map(|(mode, name, tables, ..)| api::Category {
            path: (*mode).to_owned(),
            name: (*name).to_owned(),
            count: 0,
            children: tables
                .iter()
                .map(|(_, slug, name, _)| api::Category {
                    path: format!("{mode}/{slug}"),
                    name: (*name).to_owned(),
                    count: 0,
                    children: Vec::new(),
                })
                .collect(),
        })
        .collect();
    roots.push(api::Category {
        path: NONE.to_owned(),
        name: "Not in the catalog".to_owned(),
        count: 0,
        children: Vec::new(),
    });
    for row in &catalog.objects {
        let segments = category(&row.fields);
        let mut level = &mut roots;
        let mut at = String::new();
        let segments = if segments.is_empty() {
            vec![(NONE.to_owned(), String::new())]
        } else {
            segments
        };
        for (slug, name) in segments {
            at = if at.is_empty() { slug } else { format!("{at}/{slug}") };
            let i = match level.iter().position(|c| c.path == at) {
                Some(i) => i,
                None => {
                    level.push(api::Category {
                        path: at.clone(),
                        name,
                        count: 0,
                        children: Vec::new(),
                    });
                    level.len() - 1
                }
            };
            level[i].count += 1;
            level = &mut level[i].children;
        }
    }
    // Subcategories in table order, unnamed ones last; empty categories stay for a stable tree.
    for mode in &mut roots {
        if let Some((_, _, tables, ..)) = MODES.iter().find(|m| m.0 == mode.path) {
            for cat in &mut mode.children {
                let subs = tables
                    .iter()
                    .find(|t| cat.path.ends_with(&format!("/{}", t.1)))
                    .map_or(&[][..], |t| t.3);
                let rank = |c: &api::Category| {
                    subs.iter()
                        .position(|s| c.path.ends_with(&format!("/{}", s.1)))
                        .unwrap_or(usize::MAX)
                };
                cat.children.sort_by_key(rank);
            }
        }
    }
    roots
}

/// How a listing is sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Price,
    Pack,
}

impl std::str::FromStr for Sort {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "name" => Ok(Self::Name),
            "price" => Ok(Self::Price),
            "pack" => Ok(Self::Pack),
            _ => anyhow::bail!("sorts are name, price and pack"),
        }
    }
}

/// Whether the object in `scope` uses the library in `group`: its GLOB names it, or it is the
/// global group.
fn uses(groups: &Groups, scope: i64, group: i64) -> bool {
    group == GLOBAL || groups.semiglobal_of(scope) == Some(group)
}

const GLOBAL: i64 = plumb_db::GLOBAL_GROUP as i64;

/// The semi-global libraries, the global group first and the rest by name, with their number
/// of trees (`trees`, by group) and of listed objects using them.
pub fn libraries(catalog: &Catalog, trees: &HashMap<i64, u32>) -> Vec<api::LibrarySummary> {
    let mut groups: Vec<i64> = catalog.groups.semiglobals().filter(|&g| g != GLOBAL).collect();
    let name = |g: i64| catalog.libraries.get(&g).cloned();
    groups.sort_by_key(|&g| (name(g).is_none(), name(g).map(|n| n.to_lowercase()), g));
    groups.insert(0, GLOBAL);
    groups
        .into_iter()
        .map(|g| api::LibrarySummary {
            key: format!("plumb:library/{g:08X}"),
            name: name(g),
            global: g == GLOBAL,
            trees: trees.get(&g).copied().unwrap_or(0),
            users: catalog
                .objects
                .iter()
                .filter(|r| uses(&catalog.groups, r.scope, g))
                .count() as u32,
        })
        .collect()
}

/// The group a `library` parameter names: in hex, or as `plumb:library/<group>`.
pub fn parse_library(text: &str) -> Result<u32> {
    let hex = text.strip_prefix("plumb:").unwrap_or(text);
    let hex = hex.strip_prefix("library/").unwrap_or(hex);
    u32::from_str_radix(hex.trim_start_matches("0x"), 16).map_err(|_| {
        anyhow::anyhow!(crate::workspace::BadRequest(format!(
            "library {text} is not a group in hex or plumb:library/<group>"
        )))
    })
}

/// What a listing of objects is limited to.
#[derive(Debug, Clone, Copy, Default)]
pub struct Filter<'a> {
    /// A category path; every category if empty.
    pub category: &'a str,
    /// The group of a library: only the objects using it.
    pub library: Option<u32>,
}

/// A page of the objects under category `under` (a path; every object if empty).
pub fn objects(
    catalog: &Catalog,
    under: &str,
    sort: Sort,
    descending: bool,
    offset: usize,
    limit: usize,
    lang: u8,
) -> api::Page<api::ObjectSummary> {
    let filter = Filter {
        category: under,
        library: None,
    };
    objects_in(catalog, filter, sort, descending, offset, limit, lang)
}

/// A page of the objects `filter` lets through.
pub fn objects_in(
    catalog: &Catalog,
    filter: Filter,
    sort: Sort,
    descending: bool,
    offset: usize,
    limit: usize,
    lang: u8,
) -> api::Page<api::ObjectSummary> {
    let under = filter.category.trim_matches('/');
    let mut items: Vec<api::ObjectSummary> = catalog
        .objects
        .iter()
        .filter(|r| {
            filter
                .library
                .is_none_or(|g| uses(&catalog.groups, r.scope, i64::from(g)))
        })
        .filter_map(|r| {
            let category = path(&category(&r.fields));
            let inside = under.is_empty()
                || category == under
                || category.strip_prefix(under).is_some_and(|rest| rest.starts_with('/'));
            inside.then(|| summary(r, category, &catalog.groups, &catalog.libraries, lang))
        })
        .collect();
    let by_name = |a: &api::ObjectSummary, b: &api::ObjectSummary| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    items.sort_by(|a, b| {
        let order = match sort {
            Sort::Name => Ordering::Equal,
            Sort::Price => a.price.cmp(&b.price),
            // User content without a pack last.
            Sort::Pack => (a.pack.is_none(), &a.pack).cmp(&(b.pack.is_none(), &b.pack)),
        };
        let order = order.then_with(|| by_name(a, b));
        if descending { order.reverse() } else { order }
    });
    api::Page {
        total: items.len() as u32,
        offset: offset as u32,
        items: items.into_iter().skip(offset).take(limit).collect(),
    }
}

fn summary(
    row: &ObjectRow,
    category: String,
    groups: &Groups,
    libraries: &HashMap<i64, String>,
    lang: u8,
) -> api::ObjectSummary {
    let guid = guid(row);
    let ratings = ratings(&row.fields);
    let price = u32::from(row.field(PRICE));
    let english = row
        .catalog_name
        .as_deref()
        .or(row.name.as_deref())
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| row.key.to_string());
    let translated = row
        .translations
        .iter()
        .find(|t| t.0 == lang)
        .and_then(|t| t.1.as_deref())
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty() && *n != english);
    let (name, name_en) = match translated {
        Some(name) => (name, Some(english)),
        None => (english, None),
    };
    api::ObjectSummary {
        key: row.key.to_string(),
        uri: format!("plumb:object/{guid:08X}"),
        name,
        name_en,
        definition: row.name.clone(),
        category,
        price,
        pack: row.origin.clone(),
        layer: layer(row.layer),
        library: groups.semiglobal_of(row.scope).and_then(|g| libraries.get(&g).cloned()),
        ratings,
    }
}

#[cfg(test)]
mod tests {
    use plumb_db::{Layer, ObjectRow};
    use plumb_resources::objd::field::{GUID, MULTI_TILE_MASTER_ID};

    use super::*;

    fn row(instance: u32, name: &str, set: &[(usize, u16)]) -> ObjectRow {
        let mut fields = vec![0; 0x6C];
        for &(i, v) in set {
            fields[i] = v;
        }
        ObjectRow {
            key: format!("OBJD/7F000001/{instance:X}").parse().unwrap(),
            scope: 0x7F00_0001,
            layer: Layer::Game,
            pack: "Base".to_owned(),
            path: "objects.package".to_owned(),
            position: 0,
            idx: 0,
            origin: Some("Base".to_owned()),
            name: Some(name.to_owned()),
            catalog_name: None,
            description: None,
            translations: Vec::new(),
            fields,
        }
    }

    #[test]
    fn places_objects_by_their_sort_fields() {
        let tv = row(
            0x41A7,
            "TV",
            &[(FUNCTION_SORT, 0x8), (FUNCTION_SUB_SORT, 0x2), (PRICE, 500)],
        );
        let odd = row(0x41A8, "Odd", &[(FUNCTION_SORT, 0x8), (FUNCTION_SUB_SORT, 0x40)]);
        let door = row(0x41A9, "Door", &[(BUILD_MODE_TYPE, 0x8), (BUILD_MODE_SUBSORT, 0x1)]);
        let token = row(0x41AA, "Token", &[]);
        let tile = row(0x41AB, "TV tile", &[(FUNCTION_SORT, 0x8), (MULTI_TILE_MASTER_ID, 1)]);
        assert_eq!(path(&category(&tv.fields)), "buy/electronics/tvs-and-computers");
        assert_eq!(path(&category(&odd.fields)), "buy/electronics/bit-40");
        assert_eq!(path(&category(&door.fields)), "build/doors-and-windows/doors");
        assert_eq!(path(&category(&token.fields)), "none");
        assert!(is_tile(&tile));

        let catalog = Catalog {
            objects: vec![tv, odd, door, token],
            translated: HashMap::new(),
            groups: Groups::default(),
            libraries: HashMap::new(),
        };
        let tree = categories(&catalog);
        let electronics = &tree[0].children[3];
        assert_eq!((electronics.name.as_str(), electronics.count), ("Electronics", 2));
        let subs: Vec<&str> = electronics.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(subs, ["TVs and computers", "Unnamed 0x40"]);
        assert_eq!((tree[2].path.as_str(), tree[2].count), ("none", 1));

        let page = objects(&catalog, "buy", Sort::Price, true, 0, 10, 1);
        let names: Vec<&str> = page.items.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["TV", "Odd"]);

        let early = row(0x41AC, "Arch", &[(GUID, 0x1234)]);
        let mut late = row(0x41AD, "Arch", &[(GUID, 0x1234)]);
        late.position = 5;
        let kept = one_per_guid(vec![
            early,
            late,
            row(0x41AE, "No GUID", &[]),
            row(0x41AF, "No GUID", &[]),
        ]);
        let kept: Vec<u32> = kept.iter().map(|r| r.key.instance).collect();
        assert_eq!(kept, [0x41AD, 0x41AE, 0x41AF]);

        // An overrides copy beats a mod's object with the same GUID, and defines nothing new.
        let mut modded = row(0x41B0, "Arch", &[(GUID, 0x5678)]);
        modded.layer = Layer::User;
        let mut replaced = row(0x41B1, "Arch", &[(GUID, 0x5678)]);
        replaced.path = "G:/TS2/SP9/TSData/Res/Overrides/Overrides.package".to_owned();
        let mut alone = row(0x41B2, "Arch", &[(GUID, 0x9ABC)]);
        alone.path = replaced.path.clone();
        let kept = one_per_guid(vec![modded, replaced, alone]);
        let kept: Vec<u32> = kept.iter().map(|r| r.key.instance).collect();
        assert_eq!(kept, [0x41B1]);
    }
}
