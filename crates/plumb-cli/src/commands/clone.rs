//! `plumb clone`, `plumb fork` and `plumb revert`: objects that inherit from a game object, and
//! the parts they take over. Design: `docs/object-cloning.md`; format:
//! `docs/formats/source-tree.md#inheritance`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use clap::Args;
use plumb_core::install::packages_in_scan_order;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::Objd;
use plumb_resources::bin::filename_text;
use plumb_resources::objd::is_secondary_tile;
use plumb_resources::{StrTable, objd::field};
use plumb_source::inherit::{self, CloneSpec, Folder, Identity};
use plumb_source::{self as source, ColourOptions, GROUP_FILE, MANIFEST, PackageSymbols, Recolors, SourceTree};

use crate::commands::parse_hex;
use crate::config::Config;
use crate::context::Context;

/// Resources by key.
type Contents = BTreeMap<ResourceKey, Vec<u8>>;

/// Clone a game object: a new object, with its own GUIDs and name, that inherits everything else
/// from it until a part is forked.
#[derive(Args)]
pub struct Clone {
    /// The base: text to find in object names (OBJD filename or catalog name), a
    /// `plumb:object/<guid>` URI, or a source tree holding one object, whose edits come along.
    object: String,
    /// Folder of the new source tree (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// The clone's name: OBJD filename and catalog name.
    #[arg(long)]
    name: String,
    /// Catalog description.
    #[arg(long)]
    description: Option<String>,
    /// GUID of the lead tile (hex); by default derived from the name.
    #[arg(long, value_parser = parse_hex)]
    guid: Option<u32>,
    /// The base's group (hex), when several objects match.
    #[arg(long, value_parser = parse_hex)]
    group: Option<u32>,
    /// Which of the base's colour options the clone gets: all, default or none.
    #[arg(long, default_value = "all", value_parser = parse_recolors)]
    recolors: Recolors,
    /// Fork every part at creation instead of inheriting it: the same package, all of it in files.
    #[arg(long)]
    deep: bool,
}

fn parse_recolors(s: &str) -> Result<Recolors, String> {
    Recolors::parse(s).ok_or_else(|| "all, default or none".to_owned())
}

impl Clone {
    pub fn run(self, cx: &Context) -> Result<()> {
        cx.check_output(&self.out)?;
        let config = cx.config()?;
        let game_package = Package::open(config.objects_package()?)?;
        let game = PackageSymbols::new(&game_package);
        let (base, from) = self.base(&game_package, &game)?;
        let (base_group, tiles) = inherit::base_object(&game, base).context("the base is not a game object")?;
        let names = inherit::tile_names(&self.name, &tiles);
        let mut taken = taken_guids(config, &game_package);
        let mut guids = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let guid = match (i, self.guid) {
                (0, Some(g)) if !is_free(&taken, g, name) => bail!("GUID 0x{g:08X} is taken"),
                (0, Some(g)) => g,
                _ => derive_guid(&self.name, i, name, &taken),
            };
            taken.insert(guid, None);
            guids.push(guid);
        }
        let colours = colour_options(config)?;
        let spec = CloneSpec {
            base,
            name: &self.name,
            description: self.description.as_deref(),
            guids: &guids,
            recolors: self.recolors,
            deep: self.deep,
            from: from.as_ref(),
            index: game_package.header.index_format(),
        };
        let cloned = inherit::clone_object(&game, Some(&colours), &spec)?;
        let options = source::BuildOptions {
            base: Some(&game),
            sima: Some(&sima_source::Compiler),
            colours: Some(&colours),
        };
        let built = source::build(&cloned.tree, &options)?;
        cloned.tree.write(&self.out)?;
        for ((tile, name), guid) in tiles.iter().zip(&names).zip(&guids) {
            println!("OBJD 0x{:04X} 0x{:08X} → 0x{guid:08X} {name}", tile.instance, tile.guid);
        }
        let report = &built.report;
        println!(
            "cloned {} (group 0x{base_group:08X}) into {} as {:?}: {} files, {} resources inherited, {} colour options",
            tiles[0].filename,
            self.out.display(),
            self.name,
            cloned.tree.files.len(),
            report.inherited,
            report.recolored
        );
        for w in &report.warnings {
            println!("warning: {w}");
        }
        Ok(())
    }

    /// The base's lead GUID, and with a source tree, its resources by the base group's keys.
    fn base(&self, package: &Package, game: &PackageSymbols) -> Result<(u32, Option<Contents>)> {
        if let Some(guid) = self.object.strip_prefix("plumb:object/") {
            return Ok((parse_hex(guid).context("a GUID in hex")?, None));
        }
        let path = Path::new(&self.object);
        if path.join(MANIFEST).is_file() {
            let (guid, from) = tree_object(path, game)?;
            return Ok((guid, Some(from)));
        }
        Ok((find_object(package, &self.object, self.group)?, None))
    }
}

/// The lead GUID of the one object in the source tree at `dir`, and the resources the tree builds
/// for it under the game object's group.
fn tree_object(dir: &Path, game: &PackageSymbols) -> Result<(u32, Contents)> {
    let tree = SourceTree::read(dir)?;
    let built = source::build(
        &tree,
        &source::BuildOptions {
            base: Some(game),
            sima: Some(&sima_source::Compiler),
            colours: None,
        },
    )?;
    let objds: Vec<(ResourceKey, Objd)> = built
        .resources
        .iter()
        .filter(|(k, _)| k.type_id == TypeId::OBJD)
        .filter_map(|(k, d)| Some((*k, Objd::parse(d).ok()?)))
        .collect();
    let groups: BTreeSet<u32> = objds.iter().map(|(k, _)| k.group).collect();
    let [group] = groups.iter().copied().collect::<Vec<_>>()[..] else {
        bail!(
            "{} has {} object groups; clone one at a time",
            dir.display(),
            groups.len()
        );
    };
    let (_, lead) = objds
        .iter()
        .find(|(_, o)| !is_secondary_tile(&o.fields))
        .context("no lead OBJD")?;
    let guid = lead.guid();
    let base = game
        .object_key(guid)
        .with_context(|| format!("0x{guid:08X} is not a game object; only game objects can be bases yet"))?;
    let from = built
        .resources
        .iter()
        .filter(|(k, _)| k.group == group)
        .map(|(k, d)| {
            (
                ResourceKey {
                    group: base.group,
                    ..*k
                },
                d.to_vec(),
            )
        })
        .collect();
    Ok((guid, from))
}

/// The lead GUID of the game object whose OBJD filename or catalog name matches `query`: an
/// exact match, else the only partial one.
pub fn find_object(game: &Package, query: &str, group: Option<u32>) -> Result<u32> {
    use source::Resources as _;
    let mut objects: Vec<(u32, u32, Vec<String>)> = Vec::new();
    for key in game.entries.iter().map(|e| e.key) {
        if key.type_id != TypeId::OBJD || group.is_some_and(|g| g != key.group) {
            continue;
        }
        let Some(objd) = game.get(&key).and_then(|d| Objd::parse(&d).ok()) else {
            continue;
        };
        if is_secondary_tile(&objd.fields) {
            continue;
        }
        let ctss = ResourceKey::new(
            TypeId::CTSS,
            key.group,
            u32::from(objd.fields[field::CATALOG_STRINGS_ID]),
            0,
        );
        let catalog = game.get(&ctss).and_then(|d| StrTable::parse(&d).ok()).and_then(|t| {
            t.get_or_default(1, 0)
                .map(|s| String::from_utf8_lossy(&s.value).into_owned())
        });
        let titles = [Some(filename_text(&objd.filename)), catalog.filter(|c| !c.is_empty())];
        objects.push((objd.guid(), key.group, titles.into_iter().flatten().collect()));
    }
    let needle = query.to_lowercase();
    let matching = |exact: bool| -> Vec<&(u32, u32, Vec<String>)> {
        let mut found: Vec<_> = objects
            .iter()
            .filter(|(_, _, t)| {
                t.iter().any(|t| {
                    if exact {
                        t.to_lowercase() == needle
                    } else {
                        t.to_lowercase().contains(&needle)
                    }
                })
            })
            .collect();
        found.sort_by_key(|(g, _, _)| *g);
        found.dedup_by_key(|(g, _, _)| *g);
        found
    };
    let exact = matching(true);
    let found = if exact.len() == 1 { exact } else { matching(false) };
    match found.as_slice() {
        [(guid, _, _)] => Ok(*guid),
        [] => bail!("no object matches {query:?}"),
        many => {
            for (guid, group, t) in many.iter().take(30) {
                eprintln!("  0x{guid:08X} group 0x{group:08X}  {}", t.join(" / "));
            }
            if many.len() > 30 {
                eprintln!("  … and {} more", many.len() - 30);
            }
            bail!(
                "{} objects match {query:?}; be more specific, pass --group or plumb:object/<guid>",
                many.len()
            )
        }
    }
}

/// Fork inherited parts of a clone or override into files of its folder, to edit them there.
#[derive(Args)]
pub struct Fork {
    /// The group folder that inherits.
    folder: PathBuf,
    /// Parts to fork: `TYPE/INSTANCE` (`TTAB/81`) or a tree's name.
    #[arg(required_unless_present = "all")]
    resources: Vec<String>,
    /// Fork every part still inherited: the clone becomes deep.
    #[arg(long, conflicts_with = "resources")]
    all: bool,
}

impl Fork {
    pub fn run(self, cx: &Context) -> Result<()> {
        let config = cx.config()?;
        let (root, folder_path) = tree_root(&self.folder)?;
        cx.check_output(&root)?;
        let tree = SourceTree::read(&root)?;
        let game_package = Package::open(config.objects_package()?)?;
        let game = PackageSymbols::new(&game_package);
        let colours = colour_options(config)?;
        let folder = inherit::open_folder(&tree, &folder_path, &game, Some(&colours), Some(&sima_source::Compiler))?;
        let mut keys = BTreeSet::new();
        if self.all {
            keys.extend(folder.unforked());
        }
        for token in &self.resources {
            keys.extend(folder.resolve(token)?);
        }
        if keys.is_empty() {
            println!("nothing left to fork");
            return Ok(());
        }
        let keys: Vec<ResourceKey> = keys.into_iter().collect();
        let identity = identity(config, &game_package, &folder, &keys)?;
        let forked = inherit::fork(
            &tree,
            &folder.path,
            &folder.inheritance,
            &keys,
            identity.as_ref(),
            None,
            &folder.current,
            &game,
        )?;
        for (path, data) in &forked.files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&file, data)?;
        }
        for key in &forked.keys {
            println!("forked {}", inherit::resource_token(key.type_id, key.instance));
        }
        for path in forked.files.keys() {
            println!("wrote {path}; `plumb revert` it to inherit it again");
        }
        Ok(())
    }
}

/// The identity forks of a clone's OBJDs and catalog strings take: the one its files give, with a
/// new GUID for each tile OBJD being forked that has none yet. `None` for an override, or a
/// clone without its lead's OBJD.
fn identity(config: &Config, game: &Package, folder: &Folder, keys: &[ResourceKey]) -> Result<Option<Identity>> {
    if folder.inheritance.is_override {
        return Ok(None);
    }
    let tiles = &folder.inheritance.tiles;
    let needs = |type_id: TypeId, instance: u32| keys.iter().any(|k| k.type_id == type_id && k.instance == instance);
    let Some(mut identity) = inherit::identity_of(&folder.inheritance, &folder.current) else {
        if tiles
            .iter()
            .any(|t| needs(TypeId::OBJD, t.instance) || needs(TypeId::CTSS, t.catalog_strings))
        {
            bail!(
                "the lead's OBJD (0x{:04X}) isn't forked, so the clone has no name",
                tiles[0].instance
            );
        }
        return Ok(None);
    };
    let names = inherit::tile_names(&identity.name, tiles);
    let mut taken = taken_guids(config, game);
    for (i, (tile, name)) in tiles.iter().zip(&names).enumerate() {
        if needs(TypeId::OBJD, tile.instance) && !identity.guids.contains_key(&tile.guid) {
            let guid = derive_guid(&identity.name, i, name, &taken);
            taken.insert(guid, None);
            identity.guids.insert(tile.guid, guid);
        }
    }
    Ok(Some(identity))
}

/// Revert forked parts: delete their files, so the part is inherited again. In a tree that
/// overrides the game (`plumb extract`), the game's copy comes back.
#[derive(Args)]
pub struct Revert {
    /// Files of a source tree, or with `--folder`, parts (`TYPE/INSTANCE` or a tree's name).
    targets: Vec<String>,
    /// The group folder the parts are in.
    #[arg(long)]
    folder: Option<PathBuf>,
}

impl Revert {
    pub fn run(self, cx: &Context) -> Result<()> {
        let config = cx.config()?;
        let game_package = Package::open(config.objects_package()?)?;
        let game = PackageSymbols::new(&game_package);
        let colours = colour_options(config)?;
        for target in &self.targets {
            let (root, folder_path, file) = match &self.folder {
                Some(folder) if !Path::new(target).is_file() => {
                    let (root, folder_path) = tree_root(folder)?;
                    (root, folder_path, None)
                }
                _ => {
                    let path = Path::new(target);
                    let (root, rel) = tree_root(path)?;
                    let tree = SourceTree::read(&root)?;
                    let folder =
                        group_folder_of(&tree, &rel).with_context(|| format!("{target} is not in a group folder"))?;
                    (root, folder, Some(rel))
                }
            };
            cx.check_output(&root)?;
            let tree = SourceTree::read(&root)?;
            let group_path = format!("{folder_path}{GROUP_FILE}");
            let (_, inherits) = source::read_group_file(&group_path, &tree.files[&group_path])?;
            let removed = match inherits {
                Some(_) => {
                    let folder =
                        inherit::open_folder(&tree, &folder_path, &game, Some(&colours), Some(&sima_source::Compiler))?;
                    let files = match &file {
                        Some(f) => vec![f.clone()],
                        None => {
                            let keys = folder.resolve(target)?;
                            let files: BTreeSet<String> =
                                keys.iter().filter_map(|k| folder.files.get(k).cloned()).collect();
                            if files.is_empty() {
                                bail!("{target} isn't forked");
                            }
                            files.into_iter().collect()
                        }
                    };
                    revert_forks(&root, &tree, &folder, &files)?
                }
                None => revert_override(&root, &tree, &folder_path, file.as_deref(), target, &game)?,
            };
            for path in removed {
                println!("reverted {path}");
            }
        }
        Ok(())
    }
}

/// Deletes the fork files `files` of a folder that inherits, or for its `group.toml`, the
/// `semiglobal` key. Refuses files holding anything not inherited, or a clone's tile OBJD.
fn revert_forks(root: &Path, tree: &SourceTree, folder: &Folder, files: &[String]) -> Result<Vec<String>> {
    let group_path = format!("{}{GROUP_FILE}", folder.path);
    let mut removed = Vec::new();
    for file in files {
        let keys: Vec<ResourceKey> = folder
            .files
            .iter()
            .filter(|(_, f)| *f == file)
            .map(|(k, _)| *k)
            .collect();
        if keys.is_empty() {
            bail!("{file} builds nothing of {}", folder.path);
        }
        for key in &keys {
            let token = inherit::resource_token(key.type_id, key.instance);
            if !folder.inheritance.resources.contains_key(key) {
                bail!("{file} builds {token}, which isn't inherited; delete the file to remove it");
            }
            let tile = folder.inheritance.tiles.iter().any(|t| t.instance == key.instance);
            if !folder.inheritance.is_override && key.type_id == TypeId::OBJD && tile {
                bail!("{token} carries the clone's GUID and can't be inherited");
            }
        }
        if *file == group_path {
            let text = std::str::from_utf8(&tree.files[file])?;
            let edit = source::set_field(file, text, "semiglobal", None)?;
            std::fs::write(root.join(file), edit.apply(text))?;
        } else {
            remove(root, file)?;
        }
        removed.push(file.clone());
    }
    Ok(removed)
}

/// Deletes a file of a tree without `[inherit]` whose resources the game has, so the game's copy
/// applies again.
fn revert_override(
    root: &Path,
    tree: &SourceTree,
    folder: &str,
    file: Option<&str>,
    target: &str,
    game: &PackageSymbols,
) -> Result<Vec<String>> {
    let (origin, _) = source::file_resources(tree, Some(&sima_source::Compiler))?;
    let files: BTreeSet<String> = match file {
        Some(f) => [f.to_owned()].into(),
        None => {
            let (type_id, instance) =
                inherit::parse_resource(target).with_context(|| format!("{target:?} is not TYPE/INSTANCE"))?;
            origin
                .iter()
                .filter(|(k, p)| k.type_id == type_id && k.instance == instance && p.starts_with(folder))
                .map(|(_, p)| p.strip_suffix(plumb_source::meta::SUFFIX).unwrap_or(p).to_owned())
                .collect()
        }
    };
    if files.is_empty() {
        bail!("nothing in {folder} is {target}");
    }
    for file in &files {
        let keys: Vec<&ResourceKey> = origin.iter().filter(|(_, p)| *p == file).map(|(k, _)| k).collect();
        if keys.is_empty() {
            bail!("{file} builds no resource");
        }
        if let Some(k) = keys.iter().find(|k| game.get(k).is_none()) {
            bail!("the game has no {k}, so {file} is not an override; delete it to remove it");
        }
        remove(root, file)?;
    }
    Ok(files.into_iter().collect())
}

/// Deletes a file of a tree and its sidecar.
fn remove(root: &Path, file: &str) -> Result<()> {
    std::fs::remove_file(root.join(file)).with_context(|| format!("deleting {file}"))?;
    let sidecar = root.join(format!("{file}{}", plumb_source::meta::SUFFIX));
    if sidecar.is_file() {
        std::fs::remove_file(sidecar)?;
    }
    Ok(())
}

/// The source tree `path` is in (the nearest folder above with a `package.toml`), and `path`
/// relative to it with `/` separators.
fn tree_root(path: &Path) -> Result<(PathBuf, String)> {
    let path = std::path::absolute(path)?;
    let root = path
        .ancestors()
        .find(|d| d.join(MANIFEST).is_file())
        .with_context(|| format!("{} is not in a source tree (no {MANIFEST} above it)", path.display()))?;
    let rel = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
    let rel = if path.is_dir() && !rel.is_empty() {
        format!("{rel}/")
    } else {
        rel
    };
    Ok((root.to_path_buf(), rel))
}

/// The group folder (with its `/`) holding the file `rel`: the deepest one with a `group.toml`.
fn group_folder_of(tree: &SourceTree, rel: &str) -> Option<String> {
    tree.files
        .keys()
        .filter_map(|p| p.strip_suffix(GROUP_FILE))
        .filter(|f| rel.starts_with(f))
        .max_by_key(|f| f.len())
        .map(str::to_owned)
}

/// The colour options of the game: the material overrides in each pack's `Res/Catalog` and, with
/// CEP installed, `Res/Sims3D/*MMAT*.package`; a later pack's copy of a key replaces an earlier
/// one's. Downloads are not read, so other creators' recolours are not inherited.
pub fn colour_options(config: &Config) -> Result<ColourOptions> {
    let mut colours = ColourOptions::default();
    for pack in plumb_core::install::find_uc_packs(&config.game_dir) {
        let res = pack.data_dir.join("Res");
        let mut paths = packages_in_scan_order(&res.join("Catalog"), &[]);
        let sims3d = res.join("Sims3D");
        paths.extend(packages_in_scan_order(&sims3d, &[]).into_iter().filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            p.parent() == Some(sims3d.as_path()) && name.contains("mmat")
        }));
        for path in paths {
            let package = Package::open(&path).with_context(|| format!("reading {}", path.display()))?;
            if package.entries_of_type(TypeId::MMAT).next().is_some() {
                colours.add(&package);
            }
        }
    }
    Ok(colours)
}

/// Whether a folder of `tree` inherits.
pub fn inherits(tree: &SourceTree) -> bool {
    tree.files
        .iter()
        .filter(|(p, _)| p.ends_with(GROUP_FILE))
        .any(|(p, d)| matches!(source::read_group_file(p, d), Ok((_, Some(_)))))
}

/// GUIDs already in use: every OBJD in the game, and in Downloads with the object's filename. A
/// Downloads object with the filename a clone tile is about to get is most likely an earlier
/// build of the same clone, so its GUID stays usable for that tile.
pub type Taken = BTreeMap<u32, Option<String>>;

pub fn taken_guids(config: &Config, game: &Package) -> Taken {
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
        for path in packages_in_scan_order(&downloads, &[]) {
            if let Ok(p) = Package::open(&path) {
                add(&p, false);
            }
        }
    }
    taken
}

/// Whether `guid` can go to the tile named `tile_name`.
pub fn is_free(taken: &Taken, guid: u32, tile_name: &str) -> bool {
    match taken.get(&guid) {
        None => true,
        Some(Some(name)) => *name == tile_name.to_lowercase(),
        Some(None) => false,
    }
}

/// FNV-1a, 32 bits.
fn fnv1a(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0x811C_9DC5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// A GUID for tile `tile` of the object `name`: the same name gives the same GUIDs, unless one
/// is taken by another object.
pub fn derive_guid(name: &str, tile: usize, tile_name: &str, taken: &Taken) -> u32 {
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
