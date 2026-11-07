//! `plumb survey clone`: clones every object of the game's objects.package in memory, shallow
//! and deep, and builds each. Per object: the shallow clone, the deep one and the deep one
//! without its `[inherit]` table build the same resources (name tables by their US English
//! strings); every resource is the base's bytes except the fields a clone changes, checked as
//! field diffs; the private trees its trees, interactions and function table name are there as
//! they are in the base; its GUIDs are free. The gate is 0 mismatches. Design:
//! `docs/object-cloning.md#tests`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::objd::is_secondary_tile;
use plumb_resources::ttab::TtabBody;
use plumb_resources::{Bhav, Cpf, Objd, Objf, StrTable, Ttab};
use plumb_source::inherit::{self, CloneSpec, Inheritance};
use plumb_source::workshop::{TakenGuids, colour_options};
use plumb_source::{self as source, ColourOptions, GROUP_FILE, LOCAL_GROUP, PackageSymbols, Recolors, SourceTree};
use rayon::prelude::*;
use simantics_asm::refs::{Target, references};

use crate::config::Config;

const MAX_EXAMPLES: usize = 30;
const DESCRIPTION: &str = "Cloned by plumb survey clone";

/// OBJD fields a clone may change.
const OBJD_FIELDS: [&str; 10] = [
    "name",
    "name_tail",
    "name_hex",
    "stored_name",
    "guid",
    "diagonal_selector_guid",
    "grid_aligned_selector_guid",
    "proxy_guid",
    "job_object_guid",
    "original_guid",
];

#[derive(Debug, Default, serde::Serialize)]
struct Stats {
    objects: usize,
    multi_tile: usize,
    tiles: usize,
    /// Resources the shallow clones inherit.
    inherited: usize,
    /// Of those, re-keyed colour options.
    recolored: usize,
    /// Files of the shallow and the deep clones, with their sidecars.
    shallow_files: usize,
    deep_files: usize,
    /// Trees of the clones that name a base tile by GUID, and the sites.
    base_guid_trees: usize,
    base_guid_sites: usize,
    /// Objects whose clone fails to be made or built, or differs anywhere it shouldn't.
    mismatches: usize,
    examples: Vec<String>,
}

impl Stats {
    fn merge(&mut self, o: Stats) {
        self.objects += o.objects;
        self.multi_tile += o.multi_tile;
        self.tiles += o.tiles;
        self.inherited += o.inherited;
        self.recolored += o.recolored;
        self.shallow_files += o.shallow_files;
        self.deep_files += o.deep_files;
        self.base_guid_trees += o.base_guid_trees;
        self.base_guid_sites += o.base_guid_sites;
        self.mismatches += o.mismatches;
        for e in o.examples {
            if self.examples.len() < MAX_EXAMPLES {
                self.examples.push(e);
            }
        }
    }
}

pub fn run(config: &Config, out_dir: &Path) -> Result<()> {
    let started = Instant::now();
    let package = Package::open(config.objects_package()?)?;
    let game = PackageSymbols::new(&package);
    let colours = colour_options(&config.game_dir)?;
    let mut taken = TakenGuids::default();
    let mut leads = Vec::new();
    for e in package.entries_of_type(TypeId::OBJD) {
        let Some(objd) = package.read(e).ok().and_then(|d| Objd::parse(&d).ok()) else {
            continue;
        };
        taken.insert_game(objd.guid());
        if !is_secondary_tile(&objd.fields) && game.object_key(objd.guid()) == Some(e.key) {
            leads.push(objd.guid());
        }
    }
    leads.sort();
    leads.dedup();
    let stats = leads
        .par_iter()
        .map(|&guid| survey_object(&package, &game, &colours, &taken, guid))
        .reduce(Stats::default, |mut a, b| {
            a.merge(b);
            a
        });

    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("clone.json"), serde_json::to_string_pretty(&stats)?)?;
    let objds = package.entries_of_type(TypeId::OBJD).count();
    let md = report(&stats, objds, colours.len(), started.elapsed().as_secs_f64());
    std::fs::write(out_dir.join("clone.md"), &md)?;
    println!("{md}");
    super::verdict(&[], stats.mismatches)
}

type Contents = BTreeMap<ResourceKey, Vec<u8>>;

fn survey_object(
    package: &Package,
    game: &PackageSymbols,
    colours: &ColourOptions,
    taken: &TakenGuids,
    guid: u32,
) -> Stats {
    let mut stats = Stats {
        objects: 1,
        ..Default::default()
    };
    if let Err(e) = check_object(package, game, colours, taken, guid, &mut stats) {
        stats.mismatches = 1;
        stats.examples.push(format!("0x{guid:08X}: {e}"));
    }
    stats
}

fn check_object(
    package: &Package,
    game: &PackageSymbols,
    colours: &ColourOptions,
    taken: &TakenGuids,
    guid: u32,
    stats: &mut Stats,
) -> Result<(), String> {
    let (base_group, tiles) = inherit::base_object(game, guid).ok_or("no base")?;
    let name = format!("Survey clone {guid:08X}");
    let names = inherit::tile_names(&name, &tiles);
    let mut taken = taken.clone();
    let mut guids = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let g = taken.derive(&name, i, n);
        taken.insert_game(g);
        guids.push(g);
    }
    if let Some(g) = guids.iter().find(|g| game.object_key(**g).is_some()) {
        return Err(format!("the GUID 0x{g:08X} is the game's"));
    }
    stats.tiles = tiles.len();
    stats.multi_tile = usize::from(tiles.len() > 1);
    let spec = |deep| CloneSpec {
        base: guid,
        name: &name,
        description: Some(DESCRIPTION),
        guids: &guids,
        recolors: Recolors::All,
        deep,
        from: None,
        index: package.header.index_format(),
    };
    let shallow = inherit::clone_object(game, Some(colours), &spec(false)).map_err(|e| format!("shallow: {e:#}"))?;
    let deep = inherit::clone_object(game, Some(colours), &spec(true)).map_err(|e| format!("deep: {e:#}"))?;
    stats.shallow_files = shallow.tree.files.len();
    stats.deep_files = deep.tree.files.len();

    let built = source::build(
        &shallow.tree,
        &source::BuildOptions {
            base: Some(game),
            sima: None,
            colours: Some(colours),
        },
    )
    .map_err(|e| format!("shallow build: {e}"))?;
    stats.inherited = built.report.inherited;
    stats.recolored = built.report.recolored;
    for w in &built.report.warnings {
        if let Some(sites) = w.message.split(" refers to the base by GUID (").nth(1) {
            stats.base_guid_trees += 1;
            stats.base_guid_sites += sites.matches("names 0x").count();
        }
    }
    let from_shallow = contents(built.resources);
    let from_deep = build(&deep.tree, game, Some(colours)).map_err(|e| format!("deep build: {e}"))?;
    let plain = without_inherit(&deep.tree, &deep.folder);
    let from_plain = build(&plain, game, None).map_err(|e| format!("deep build without [inherit]: {e}"))?;
    let shallow_english = english(&from_shallow);
    if let Some(key) = first_difference(&shallow_english, &english(&from_deep)) {
        return Err(format!("the deep clone builds {key} differently"));
    }
    if let Some(key) = first_difference(&shallow_english, &english(&from_plain)) {
        return Err(format!("the deep clone without [inherit] builds {key} differently"));
    }

    check_lineage(game, colours, &shallow, &deep)?;
    check_against_base(
        package,
        colours,
        &shallow.inheritance,
        &from_shallow,
        &name,
        &guids,
        base_group,
    )?;
    check_references(package, base_group, &from_shallow)
}

/// A fresh deep clone has every part forked, a fresh shallow one no part added, and neither's
/// forks have a base that moved.
fn check_lineage(
    game: &PackageSymbols,
    colours: &ColourOptions,
    shallow: &inherit::Cloned,
    deep: &inherit::Cloned,
) -> Result<(), String> {
    let lineage = |cloned: &inherit::Cloned| -> Result<inherit::Lineage, String> {
        let folder = inherit::open_folder(&cloned.tree, &cloned.folder, game, Some(colours), None)
            .map_err(|e| format!("{e:#}"))?;
        Ok(folder.lineage(&cloned.tree, game))
    };
    for (what, cloned, all_forked) in [("shallow", shallow, false), ("deep", deep, true)] {
        let l = lineage(cloned).map_err(|e| format!("{what} lineage: {e}"))?;
        if let Some(p) = l.drifted().next() {
            return Err(format!("the {what} clone's {} has a base that moved", p.key));
        }
        if let Some(p) = l.with_status(inherit::PartStatus::Added).next() {
            return Err(format!("the {what} clone's {} is added", p.key));
        }
        if let Some(p) = l
            .with_status(inherit::PartStatus::Inherited)
            .next()
            .filter(|_| all_forked)
        {
            return Err(format!("the deep clone still inherits {}", p.key));
        }
        if l.with_status(inherit::PartStatus::Forked).next().is_none() {
            return Err(format!("the {what} clone forks nothing"));
        }
    }
    Ok(())
}

fn build(tree: &SourceTree, game: &PackageSymbols, colours: Option<&ColourOptions>) -> Result<Contents, String> {
    source::build(
        tree,
        &source::BuildOptions {
            base: Some(game),
            sima: None,
            colours,
        },
    )
    .map(|b| contents(b.resources))
    .map_err(|e| e.to_string())
}

fn contents(resources: BTreeMap<ResourceKey, Cow<[u8]>>) -> Contents {
    resources.into_iter().map(|(k, d)| (k, d.into_owned())).collect()
}

fn english(resources: &Contents) -> Contents {
    resources
        .iter()
        .map(|(k, d)| (*k, source::english_only(k, d, true).unwrap_or_else(|| d.clone())))
        .collect()
}

fn first_difference(a: &Contents, b: &Contents) -> Option<ResourceKey> {
    a.keys().chain(b.keys()).find(|k| a.get(k) != b.get(k)).copied()
}

fn without_inherit(tree: &SourceTree, folder: &str) -> SourceTree {
    let mut files = tree.files.clone();
    let path = format!("{folder}{GROUP_FILE}");
    let text = String::from_utf8_lossy(&files[&path]).into_owned();
    let kept = text.split("\n[inherit]").next().unwrap_or_default().to_owned();
    files.insert(path, kept.into_bytes());
    SourceTree { files }
}

/// Every resource of the clone is the base's, except the fields a clone changes; the clone has
/// every resource of the base's group but other objects' own, and the base's colour options.
fn check_against_base(
    package: &Package,
    colours: &ColourOptions,
    inheritance: &Inheritance,
    built: &Contents,
    name: &str,
    guids: &[u32],
    base_group: u32,
) -> Result<(), String> {
    let tiles = &inheritance.tiles;
    let tile_guids: HashSet<u32> = tiles.iter().map(|t| t.guid).collect();
    let objds: HashSet<u32> = package
        .entries_of_type(TypeId::OBJD)
        .filter(|e| e.key.group == base_group)
        .map(|e| e.key.instance)
        .collect();
    let others: HashSet<u32> = objds
        .iter()
        .filter(|i| !tiles.iter().any(|t| t.instance == **i))
        .copied()
        .collect();
    let catalog: HashSet<u32> = tiles.iter().map(|t| t.catalog_strings).collect();
    let mut expected = BTreeSet::new();
    for e in package.entries.iter().filter(|e| e.key.group == base_group) {
        let key = e.key;
        let own = matches!(key.type_id, TypeId::OBJD | TypeId::OBJF | TypeId::NREF);
        if key.type_id == TypeId::DIR || (own && others.contains(&key.instance)) {
            continue;
        }
        let local = ResourceKey {
            group: LOCAL_GROUP,
            ..key
        };
        expected.insert(local);
        let base = package.read(e).map_err(|e| e.to_string())?;
        let copy = built.get(&local).ok_or_else(|| format!("{key} isn't in the clone"))?;
        let token = inherit::resource_token(key.type_id, key.instance);
        if key.type_id == TypeId::OBJD {
            let tile = tiles
                .iter()
                .position(|t| t.instance == key.instance)
                .ok_or("an OBJD of no tile")?;
            let changed = changed_fields(key.type_id, &base, copy)?;
            if let Some(f) = changed.iter().find(|f| !OBJD_FIELDS.contains(&f.as_str())) {
                return Err(format!("{token} changes {f}"));
            }
            let objd = Objd::parse(copy).map_err(|e| e.to_string())?;
            if objd.guid() != guids[tile] {
                return Err(format!("{token} has the GUID 0x{:08X}", objd.guid()));
            }
            for f in [0x15, 0x17, 0x1D, 0x34] {
                if tile_guids.contains(&objd.field_u32(f)) {
                    return Err(format!("{token} field 0x{f:02X} still names a base tile"));
                }
            }
        } else if key.type_id == TypeId::NREF {
            if **copy != *inherit::name_reference(name) {
                return Err(format!("{token} is {:?}", String::from_utf8_lossy(copy)));
            }
        } else if key.type_id == TypeId::CTSS && catalog.contains(&key.instance) {
            check_catalog(&base, copy, name).map_err(|e| format!("{token}: {e}"))?;
        } else if *base != **copy {
            return Err(format!("{token} differs from the base"));
        }
    }
    // The colour options: each of the base's, re-keyed.
    let mut found = 0;
    for tile in tiles {
        found += colours.of(tile.guid).count();
    }
    let mmats: Vec<(&ResourceKey, &Vec<u8>)> = built
        .iter()
        .filter(|(k, _)| k.type_id == TypeId::MMAT && !expected.contains(*k))
        .collect();
    if mmats.len() != found {
        return Err(format!("{} colour options for the base's {found}", mmats.len()));
    }
    for (key, data) in &mmats {
        let from = inheritance
            .recolored
            .get(key)
            .ok_or_else(|| format!("{key} isn't a re-keyed colour option"))?;
        let base = colours.get(from).ok_or("no base colour option")?.to_vec();
        let clone = Cpf::parse(data).map_err(|e| e.to_string())?;
        let old = Cpf::parse(&base).map_err(|e| e.to_string())?;
        let tile = tiles
            .iter()
            .position(|t| Some(t.guid) == old.get_u32("objectGUID"))
            .ok_or("a colour option of no tile")?;
        if clone.get_u32("objectGUID") != Some(guids[tile]) {
            return Err(format!("{key} names 0x{:08X?}", clone.get_u32("objectGUID")));
        }
        if let Some(family) = old.get_text("family")
            && clone.get_text("family") != Some(inherit::derived_family(guids[tile], &family))
        {
            return Err(format!("{key} has the family {:?}", clone.get_text("family")));
        }
        if source::fields(TypeId::MMAT, &base).is_some() {
            let changed = changed_fields(TypeId::MMAT, &base, data)?;
            let allowed = ["properties.objectGUID", "properties.family"];
            if let Some(f) = changed.iter().find(|f| !allowed.contains(&f.as_str())) {
                return Err(format!("{key} changes {f}"));
            }
        }
        expected.insert(**key);
    }
    if let Some(extra) = built.keys().find(|k| !expected.contains(k)) {
        return Err(format!("the clone has {extra}, which the base doesn't"));
    }
    Ok(())
}

/// The field paths that differ between two copies of a resource.
fn changed_fields(type_id: TypeId, old: &[u8], new: &[u8]) -> Result<Vec<String>, String> {
    let (Some(a), Some(b)) = (source::fields(type_id, old), source::fields(type_id, new)) else {
        return Err(format!("a {type_id} without fields"));
    };
    Ok(source::diff_fields(&a, &b).into_iter().map(|c| c.path).collect())
}

/// Catalog strings with the name as string 0 and the description as string 1 in every language,
/// and nothing else changed.
fn check_catalog(base: &[u8], copy: &[u8], name: &str) -> Result<(), String> {
    let (a, b) = (
        StrTable::parse(base).map_err(|e| e.to_string())?,
        StrTable::parse(copy).map_err(|e| e.to_string())?,
    );
    if a.entries.len() != b.entries.len() || a.format != b.format {
        return Err("a different table".to_owned());
    }
    let mut index: BTreeMap<u8, usize> = BTreeMap::new();
    for (x, y) in a.entries.iter().zip(&b.entries) {
        let i = index.entry(x.language).or_default();
        let value: &[u8] = match *i {
            0 => name.as_bytes(),
            1 => DESCRIPTION.as_bytes(),
            _ => &x.value,
        };
        *i += 1;
        if x.language != y.language || x.description != y.description || y.value != value {
            return Err(format!("entry {} of language {} differs", *i - 1, x.language));
        }
    }
    Ok(())
}

/// The private trees the clone's trees, interactions and function tables name are there exactly
/// when the base has them.
fn check_references(package: &Package, base_group: u32, built: &Contents) -> Result<(), String> {
    let base: HashSet<u32> = package
        .entries_of_type(TypeId::BHAV)
        .filter(|e| e.key.group == base_group)
        .map(|e| e.key.instance)
        .collect();
    let clone: HashSet<u32> = built
        .keys()
        .filter(|k| k.type_id == TypeId::BHAV)
        .map(|k| k.instance)
        .collect();
    let mut named = BTreeSet::new();
    for (key, data) in built {
        match key.type_id {
            TypeId::BHAV => {
                if let Ok(bhav) = Bhav::parse(data) {
                    for r in references(&bhav) {
                        if let Target::Tree { instance } = r.target {
                            named.insert(u32::from(instance));
                        }
                    }
                }
            }
            TypeId::TTAB => {
                if let Ok(Ttab {
                    body: TtabBody::Table(t),
                    ..
                }) = Ttab::parse(data)
                {
                    for i in &t.interactions {
                        named.extend([u32::from(i.action), u32::from(i.guard)]);
                    }
                }
            }
            TypeId::OBJF => {
                if let Ok(objf) = Objf::parse(data) {
                    for h in &objf.hooks {
                        named.extend([u32::from(h.action), u32::from(h.guard)]);
                    }
                }
            }
            _ => {}
        }
    }
    for instance in named.into_iter().filter(|i| (0x1000..0x2000).contains(i)) {
        if base.contains(&instance) != clone.contains(&instance) {
            return Err(format!("the private tree 0x{instance:04X} resolves differently"));
        }
    }
    Ok(())
}

fn report(s: &Stats, objds: usize, colours: usize, seconds: f64) -> String {
    let mut md = String::new();
    let w = &mut md;
    writeln!(w, "# Clone survey\n").unwrap();
    writeln!(
        w,
        "Every object of the game's objects.package ({objds} OBJDs) cloned shallow and deep in memory and built, with the game's {colours} colour options; {seconds:.0} s.\n"
    )
    .unwrap();
    writeln!(w, "| | Count |\n|---|---:|").unwrap();
    for (label, n) in [
        ("Objects", s.objects),
        ("Multi-tile", s.multi_tile),
        ("Tiles", s.tiles),
        ("Inherited resources", s.inherited),
        ("Re-keyed colour options", s.recolored),
        ("Shallow files", s.shallow_files),
        ("Deep files", s.deep_files),
        ("Trees naming the base by GUID", s.base_guid_trees),
        ("Sites naming the base by GUID", s.base_guid_sites),
        ("Mismatches", s.mismatches),
    ] {
        writeln!(w, "| {label} | {n} |").unwrap();
    }
    if !s.examples.is_empty() {
        writeln!(w, "\n## Mismatches\n").unwrap();
        for e in &s.examples {
            writeln!(w, "- {e}").unwrap();
        }
    }
    md
}
