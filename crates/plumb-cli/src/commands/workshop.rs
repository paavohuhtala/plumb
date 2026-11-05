//! `plumb extract` and `plumb clone`: the object workshop. Extract writes a game object's group as a
//! source tree that overrides it; clone turns a tree into a standalone copy of the object. See
//! `docs/formats/source-tree.md#extract-and-clone`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use plumb_core::dbpf::IndexFormat;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::{FILENAME_LEN, filename_text};
use plumb_resources::objd::field;
use plumb_resources::{Cpf, Objd, StrTable};
use simantics_asm::forms;

use clap::Args;

use crate::commands::parse_hex;
use crate::config::Config;
use crate::context::Context;
use plumb_source::{self as source, GROUP_FILE, LOCAL_GROUP, MANIFEST, PackageSymbols, SourceTree};

/// Extract a game object's group from objects.package into a source tree that overrides it.
#[derive(Args)]
pub struct Extract {
    /// Text to find in object names (OBJD filename or catalog name).
    query: String,
    /// Folder to create (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// The object's group (hex), when several objects match.
    #[arg(long, value_parser = parse_hex)]
    group: Option<u32>,
    /// Also extract the object's semi-global group. Building it overrides that semi-global for
    /// every object that uses it.
    #[arg(long)]
    semiglobal: bool,
}

impl Extract {
    pub fn run(self, cx: &Context) -> Result<()> {
        extract(cx.config()?, &self.query, self.group, self.semiglobal, &self.out)
    }
}

/// Clone the object in a source tree into a standalone object: new GUIDs, the package's own
/// group, the new name in its OBJDs and catalog strings.
#[derive(Args)]
pub struct CloneObject {
    /// Source tree holding the object, e.g. from `plumb extract`.
    source: PathBuf,
    /// Folder to create (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// The clone's name: OBJD filename and catalog name.
    #[arg(long)]
    name: String,
    /// Catalog description.
    #[arg(long)]
    description: Option<String>,
    /// GUID of the first tile (hex); by default derived from the name.
    #[arg(long, value_parser = parse_hex)]
    guid: Option<u32>,
    /// Don't copy the game's colour options (MMAT material overrides) to the clone.
    #[arg(long)]
    no_recolors: bool,
}

impl CloneObject {
    pub fn run(self, cx: &Context) -> Result<()> {
        clone(
            cx.config()?,
            &self.source,
            &self.out,
            &self.name,
            self.description.as_deref(),
            self.guid,
            !self.no_recolors,
        )
    }
}

/// OBJD fields that hold another object's GUID; a clone points the ones naming its own tiles at
/// the new GUIDs.
const GUID_FIELDS: [usize; 5] = [
    field::GUID,
    0x15, // diagonal selector
    0x17, // grid-aligned selector
    field::PROXY_GUID,
    0x34, // job object
];

/// Objects of a package by group: the OBJD filenames and catalog names.
fn object_titles(package: &Package) -> BTreeMap<u32, Vec<String>> {
    let mut titles: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for e in package.entries_of_type(TypeId::OBJD) {
        let Some(objd) = package.read(e).ok().and_then(|d| Objd::parse(&d).ok()) else {
            continue;
        };
        let list = titles.entry(e.key.group).or_default();
        let filename = filename_text(&objd.filename);
        let ctss = ResourceKey::new(
            TypeId::CTSS,
            e.key.group,
            objd.fields[field::CATALOG_STRINGS_ID] as u32,
            0,
        );
        let catalog = package
            .find(&ctss)
            .and_then(|c| package.read(c).ok())
            .and_then(|d| StrTable::parse(&d).ok())
            .and_then(|t| {
                t.get_or_default(1, 0)
                    .map(|s| String::from_utf8_lossy(&s.value).into_owned())
            });
        // The lead tile's names first, each name once.
        for t in [Some(filename), catalog.filter(|c| !c.is_empty())]
            .into_iter()
            .flatten()
        {
            if !list.contains(&t) {
                list.push(t);
            }
        }
    }
    titles
}

pub fn extract(config: &Config, query: &str, group: Option<u32>, semiglobal: bool, out: &Path) -> Result<()> {
    let game = Package::open(config.objects_package()?)?;
    let symbols = PackageSymbols::new(&game);
    let titles = object_titles(&game);
    let group = match group {
        Some(g) if titles.contains_key(&g) => g,
        Some(g) => bail!("group 0x{g:08X} holds no object"),
        None => pick(&titles, query)?,
    };
    let mut groups = vec![group];
    if semiglobal {
        groups.extend(symbols.semiglobal_of(group));
    }
    let mut unpacked = source::unpack_groups(&game, Some(&symbols), Some(&groups))?;
    let mut manifest = source::Manifest::of(&unpacked.tree)?;
    manifest.omit_unchanged = true;
    unpacked
        .tree
        .files
        .insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    unpacked.tree.write(out)?;
    println!(
        "extracted {} (group 0x{group:08X}{}) to {}: {} files",
        titles[&group][0],
        if groups.len() > 1 { " and its semi-global" } else { "" },
        out.display(),
        unpacked.tree.files.len()
    );
    Ok(())
}

/// The one group whose object matches `query`: an exact title match, else the only partial one.
fn pick(titles: &BTreeMap<u32, Vec<String>>, query: &str) -> Result<u32> {
    let needle = query.to_lowercase();
    let exact: Vec<_> = titles
        .iter()
        .filter(|(_, t)| t.iter().any(|t| t.to_lowercase() == needle))
        .collect();
    let partial: Vec<_> = titles
        .iter()
        .filter(|(_, t)| t.iter().any(|t| t.to_lowercase().contains(&needle)))
        .collect();
    let found = if exact.len() == 1 { &exact } else { &partial };
    match found.as_slice() {
        [(g, _)] => Ok(**g),
        [] => bail!("no object matches {query:?}"),
        many => {
            for (g, t) in many.iter().take(30) {
                eprintln!(
                    "  0x{g:08X}  {}",
                    t.iter().take(2).cloned().collect::<Vec<_>>().join(" / ")
                );
            }
            if many.len() > 30 {
                eprintln!("  … and {} more", many.len() - 30);
            }
            bail!(
                "{} objects match {query:?}; be more specific or pass --group",
                many.len()
            )
        }
    }
}

/// GUIDs already in use: every OBJD in the game and in Downloads.
/// GUIDs already in use: every OBJD in the game, and in Downloads with the object's filename. A
/// Downloads object with the filename a clone tile is about to get is most likely an earlier
/// build of the same clone, so its GUID stays usable for that tile.
type Taken = BTreeMap<u32, Option<String>>;

fn taken_guids(config: &Config, game: &Package) -> Taken {
    let mut taken = Taken::new();
    let mut add = |p: &Package, game: bool| {
        for e in p.entries_of_type(TypeId::OBJD) {
            if let Some(objd) = p.read(e).ok().and_then(|d| Objd::parse(&d).ok()) {
                let name = (!game).then(|| filename_text(&objd.filename).to_lowercase());
                // A GUID in the game, or under two names, is never free.
                let entry = taken.entry(objd.guid()).or_insert(name.clone());
                if *entry != name {
                    *entry = None;
                }
            }
        }
    };
    add(game, true);
    if let Some(downloads) = config.downloads_dir().filter(|d| d.is_dir()) {
        for path in plumb_core::install::find_packages(&downloads) {
            if let Ok(p) = Package::open(&path) {
                add(&p, false);
            }
        }
    }
    taken
}

/// Whether `guid` can go to the tile named `tile_name`.
fn is_free(taken: &Taken, guid: u32, tile_name: &str) -> bool {
    match taken.get(&guid) {
        None => true,
        Some(Some(name)) => *name == tile_name.to_lowercase(),
        Some(None) => false,
    }
}

/// The game's material overrides (MMAT) for the objects in `guids`, the colour options of the
/// catalog. They live in each pack's `Res/Catalog` and, with CEP installed, in
/// `Res/Sims3D/*MMAT*.package`; a later pack's copy of a key replaces an earlier one's.
/// Downloads are not searched, so other creators' recolours are not copied.
fn recolor_mmats(config: &Config, guids: &BTreeMap<u32, u32>) -> Result<BTreeMap<ResourceKey, Cpf>> {
    let mut found = BTreeMap::new();
    for pack in plumb_core::install::find_uc_packs(&config.game_dir) {
        let res = pack.data_dir.join("Res");
        let mut paths = plumb_core::install::find_packages(&res.join("Catalog"));
        if let Ok(dir) = std::fs::read_dir(res.join("Sims3D")) {
            paths.extend(dir.flatten().map(|e| e.path()).filter(|p| {
                let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                name.contains("mmat") && name.ends_with(".package")
            }));
        }
        for path in paths {
            let package = Package::open(&path).with_context(|| format!("reading {}", path.display()))?;
            for e in package.entries_of_type(TypeId::MMAT) {
                let Some(cpf) = package.read(e).ok().and_then(|d| Cpf::parse(&d).ok()) else {
                    continue;
                };
                if cpf.get_u32("objectGUID").is_some_and(|g| guids.contains_key(&g)) {
                    found.insert(e.key, cpf);
                }
            }
        }
    }
    Ok(found)
}

/// FNV-1a, 32 bits.
fn fnv1a(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0x811C_9DC5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// A GUID for tile `tile` of the object `name`: the same name gives the same GUIDs, unless one
/// is taken by another object.
fn derive_guid(name: &str, tile: usize, tile_name: &str, taken: &Taken) -> u32 {
    (0u32..)
        .map(|salt| {
            let mut key = format!("{}\0{tile}", name.to_lowercase());
            if salt > 0 {
                key += &format!("\0{salt}");
            }
            fnv1a(key.as_bytes())
        })
        .find(|&g| g != 0 && g != u32::MAX && is_free(taken, g, tile_name))
        .unwrap()
}

struct ObjdFile {
    path: String,
    instance: u32,
    objd: Objd,
    has_name_reference: bool,
}

pub fn clone(
    config: &Config,
    from: &Path,
    out: &Path,
    name: &str,
    description: Option<&str>,
    guid: Option<u32>,
    recolors: bool,
) -> Result<()> {
    if name.is_empty() || name.len() >= FILENAME_LEN {
        bail!("the name must be 1 to {} bytes", FILENAME_LEN - 1);
    }
    let tree = SourceTree::read(from)?;

    // The object's group folder: the one with OBJDs.
    let folders: Vec<&str> = tree.files.keys().filter_map(|p| p.strip_suffix(GROUP_FILE)).collect();
    let objects: Vec<&str> = folders
        .iter()
        .copied()
        .filter(|f| tree.files.keys().any(|p| p.starts_with(&format!("{f}objd/"))))
        .collect();
    let folder = match objects.as_slice() {
        [f] => *f,
        [] => bail!("{} has no object (objd/*.toml)", from.display()),
        _ => bail!(
            "{} has {} object groups; clone one at a time",
            from.display(),
            objects.len()
        ),
    };
    let others: Vec<_> = folders.iter().filter(|f| **f != folder).collect();

    let mut objds = Vec::new();
    for (path, data) in tree.files.range(format!("{folder}objd/")..) {
        if !path.starts_with(&format!("{folder}objd/")) {
            break;
        }
        let (instance, table) = source::read_toml_form(path, data)?;
        let (bytes, nref) = forms::objd::from_table(table).with_context(|| path.clone())?;
        objds.push(ObjdFile {
            path: path.clone(),
            instance,
            objd: Objd::parse(&bytes)?,
            has_name_reference: nref.is_some(),
        });
    }
    objds.sort_by_key(|o| o.instance);

    // The lead tile takes the name; other tiles named after the lead keep their suffix.
    let old_lead = filename_text(&objds[0].objd.filename);
    let tile_names: Vec<String> = objds
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let old = filename_text(&o.objd.filename);
            match old.strip_prefix(&old_lead) {
                _ if i == 0 => name.to_owned(),
                Some(rest) => format!("{name}{rest}"),
                None => old,
            }
        })
        .collect();
    if let Some(long) = tile_names.iter().find(|n| n.len() >= FILENAME_LEN) {
        bail!("tile name {long:?} is longer than {} bytes", FILENAME_LEN - 1);
    }

    let game = Package::open(config.objects_package()?)?;
    let mut taken = taken_guids(config, &game);
    let mut guids = BTreeMap::new();
    for (i, o) in objds.iter().enumerate() {
        let new = match (i, guid) {
            (0, Some(g)) if !is_free(&taken, g, &tile_names[0]) => bail!("GUID 0x{g:08X} is taken"),
            (0, Some(g)) => g,
            _ => derive_guid(name, i, &tile_names[i], &taken),
        };
        taken.insert(new, None);
        guids.insert(o.objd.guid(), new);
    }

    let new_folder = format!("objects/{}/", source::slug(name));
    let mut files = BTreeMap::new();
    for (path, data) in &tree.files {
        let Some(rest) = path.strip_prefix(folder) else {
            files.insert(path.clone(), data.clone());
            continue;
        };
        if rest.starts_with("objd/") {
            continue;
        }
        files.insert(format!("{new_folder}{rest}"), data.clone());
    }
    // The group moves to the package's own; the semi-global stays.
    let group_file = format!("{folder}{GROUP_FILE}");
    let old: toml::Table =
        toml::from_str(std::str::from_utf8(&tree.files[&group_file])?).with_context(|| group_file.clone())?;
    let semiglobal = old.get("semiglobal").map(|v| v.to_string());
    files.insert(
        format!("{new_folder}{GROUP_FILE}"),
        source::group_toml(LOCAL_GROUP, None, semiglobal.as_deref()).into_bytes(),
    );

    let mut catalog = HashSet::new();
    for (i, o) in objds.iter_mut().enumerate() {
        let objd = &mut o.objd;
        let old_guid = objd.guid();
        for f in GUID_FIELDS {
            let value = objd.field_u32(f);
            if let Some(&new) = guids.get(&value) {
                objd.fields[f] = new as u16;
                objd.fields[f + 1] = (new >> 16) as u16;
            }
        }
        if objd.field_u32(field::ORIGINAL_GUID) == 0 {
            objd.fields[field::ORIGINAL_GUID] = old_guid as u16;
            objd.fields[field::ORIGINAL_GUID + 1] = (old_guid >> 16) as u16;
        }
        let old_name = filename_text(&objd.filename);
        let new_name = tile_names[i].clone();
        let stored_matches = objd.name.as_deref() == Some(old_name.as_bytes());
        objd.filename = [0; FILENAME_LEN];
        objd.filename[..new_name.len()].copy_from_slice(new_name.as_bytes());
        if stored_matches {
            objd.name = Some(new_name.as_bytes().to_vec());
        }
        catalog.insert(objd.fields[field::CATALOG_STRINGS_ID] as u32);
        // The name reference (NREF), a plain name in Maxis' underscore style.
        let nref = o.has_name_reference.then(|| name.replace(' ', "_").into_bytes());
        let text = forms::objd::to_toml(&objd.to_bytes(), nref.as_deref()).context("cloned OBJD has no TOML form")?;
        let file = source::text_file(new_folder.trim_end_matches('/'), "objd", o.instance, &new_name, "toml");
        files.insert(
            file,
            format!("instance = 0x{}\n{text}", source::instance_token(o.instance)).into_bytes(),
        );
        println!("{} 0x{old_guid:08X} → 0x{:08X} {new_name}", o.path, objd.guid());
    }

    // Name references kept raw.
    for (path, data) in files.iter_mut() {
        if path.starts_with(&format!("{new_folder}raw/NREF-")) {
            *data = name.replace(' ', "_").into_bytes();
        }
    }

    // Catalog strings: the name (string 0) and, if given, the description (string 1).
    for (path, data) in files.iter_mut() {
        if !path.starts_with(&format!("{new_folder}ctss/")) {
            continue;
        }
        let (instance, table) = source::read_toml_form(path, data)?;
        if !catalog.contains(&instance) {
            continue;
        }
        let mut t = StrTable::parse(&forms::str::from_table(table).with_context(|| path.clone())?)?;
        let mut index = BTreeMap::<u8, usize>::new();
        for e in &mut t.entries {
            let i = index.entry(e.language).or_default();
            match (*i, description) {
                (0, _) => e.value = name.as_bytes().to_vec(),
                (1, Some(d)) => e.value = d.as_bytes().to_vec(),
                _ => {}
            }
            *i += 1;
        }
        let text = forms::str::to_toml(&t.to_bytes()).context("cloned catalog strings have no TOML form")?;
        *data = format!("instance = 0x{}\n{text}", source::instance_token(instance)).into_bytes();
    }

    let mut manifest = source::Manifest::of(&tree)?;
    manifest.omit_unchanged = false;
    if recolors {
        let found = recolor_mmats(config, &guids)?;
        let mut used = HashSet::new();
        for (key, mut cpf) in found {
            cpf.set_u32("objectGUID", guids[&cpf.get_u32("objectGUID").unwrap()]);
            let mut new = ResourceKey::new(key.type_id, LOCAL_GROUP, key.instance, key.resource);
            while !used.insert(new) {
                new.instance = new.instance.wrapping_add(1);
            }
            if new.resource != 0 {
                manifest.index = IndexFormat::Long;
            }
            let bytes = cpf.to_bytes();
            let (file, data) = source::mmat_file(new_folder.trim_end_matches('/'), new, &bytes)
                .unwrap_or_else(|| (format!("{new_folder}raw/{}", source::raw_name(new, false)), bytes));
            files.insert(file, data);
        }
        println!("copied {} material overrides (MMAT) for the colour options", used.len());
    }
    files.insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());

    // Code that names the original object by GUID keeps doing so; say where.
    for (path, data) in &files {
        if !path.ends_with(".sasm") {
            continue;
        }
        let text = String::from_utf8_lossy(data);
        for old in guids.keys() {
            let n = text.matches(&format!("0x{old:08X}")).count();
            if n > 0 {
                println!("note: {path} refers to the original GUID 0x{old:08X} {n} times (left unchanged)");
            }
        }
    }
    for f in others {
        println!("note: {f} is kept as it is; it still overrides that group for every object using it");
    }

    SourceTree { files }.write(out)?;
    println!("cloned into {} as {name:?}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_follow_the_name() {
        let taken = Taken::new();
        let derive = |tile, taken: &Taken| derive_guid("Blender", tile, "Blender", taken);
        assert_eq!(derive(0, &taken), derive_guid("blender", 0, "x", &taken));
        assert_ne!(derive(0, &taken), derive(1, &taken));
        let first = derive(0, &taken);
        // An earlier build of the same clone in Downloads keeps its GUID; anything else moves.
        assert_eq!(derive(0, &Taken::from([(first, Some("blender".to_owned()))])), first);
        assert_ne!(derive(0, &Taken::from([(first, Some("other".to_owned()))])), first);
        assert_ne!(derive(0, &Taken::from([(first, None)])), first);
    }
}
