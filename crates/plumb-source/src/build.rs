//! Source tree → package.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use plumb_core::dbpf::{Compression, PackageWriter};
use plumb_core::{ResourceKey, TypeId};
use simantics_asm::{Scope, assemble_allocated, declared_trees, forms};

use crate::diag::{Diagnostic, Diagnostics};
use crate::inherit::{self, ColourOptions, Inherit, RawInherit, Recolors, resource_token};
use crate::meta;
use crate::naming::{group_token, parse_key_token, parse_raw_name};
use crate::registry::{self, Kind};
use crate::sima::{Sima, SimaFile};
use crate::symbols::{GLOBAL_GROUP, PackageSymbols, Resources, tree_name};
use crate::tree::{GROUP_FILE, MANIFEST, Manifest, Names, SourceTree};
use crate::unpack::english_only;

/// Types no Maxis package stores compressed; `plumb build` doesn't compress them either.
const NEVER_COMPRESSED: [TypeId; 15] = [
    TypeId::NREF,
    TypeId::fourcc(b"PTBP"),
    TypeId::fourcc(b"EXPi"),
    TypeId(0x7B1A_CFCD),
    TypeId(0xEBFE_E342),
    TypeId(0xB182_7A47),
    TypeId(0xCD8B_6498),
    TypeId(0x0F9F_0C21),
    TypeId(0xCC2A_6A34),
    TypeId(0xAC8A_7A2E),
    TypeId(0x8DB8_AD90),
    TypeId(0x2DB5_C0F4),
    TypeId(0x6DB6_F410),
    TypeId(0xCC8A_6A69),
    TypeId(0x0ABA_73AF),
];

/// A text file the build has read already.
fn text_of(data: &[u8]) -> &str {
    std::str::from_utf8(data).unwrap_or_default()
}

/// A resource's key and contents.
type Resource = (ResourceKey, Vec<u8>);

/// A text file's contents, or where they stop being UTF-8.
pub(crate) fn utf8<'d>(path: &str, data: &'d [u8]) -> Result<&'d str, Diagnostic> {
    std::str::from_utf8(data).map_err(|e| {
        let n = e.valid_up_to();
        let valid = std::str::from_utf8(&data[..n]).unwrap_or_default();
        Diagnostic::at(path, valid, n..n, "not UTF-8")
    })
}

/// A TOML file's table.
pub(crate) fn read_toml<T: serde::de::DeserializeOwned>(path: &str, data: &[u8]) -> Result<T, Diagnostic> {
    let text = utf8(path, data)?;
    toml::from_str(&forms::normalize_newlines(text)).map_err(|e| Diagnostic::toml(path, text, &e))
}

/// A TOML form file: its `instance` and the rest of its keys.
pub fn read_toml_form(path: &str, data: &[u8]) -> Result<(u32, toml::Table), Diagnostic> {
    let mut table: toml::Table = read_toml(path, data)?;
    let instance = table
        .remove("instance")
        .and_then(|i| i.as_integer())
        .and_then(|i| u32::try_from(i).ok())
        .ok_or_else(|| Diagnostic::file(path, "needs `instance`, a 32-bit number"))?;
    Ok((instance, table))
}

/// The resources of a tree being built: raw files, and the names of the trees its `.sasm`
/// files declare.
#[derive(Default)]
struct SourceResources<'t> {
    resources: BTreeMap<ResourceKey, Cow<'t, [u8]>>,
    trees: BTreeMap<ResourceKey, Vec<u8>>,
}

impl Resources for SourceResources<'_> {
    fn keys(&self) -> Vec<ResourceKey> {
        self.resources.keys().chain(self.trees.keys()).copied().collect()
    }

    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        self.resources.get(key).map(|d| Cow::Borrowed(&**d))
    }

    fn tree_name(&self, key: &ResourceKey) -> Option<String> {
        match self.trees.get(key) {
            Some(name) => tree_name(name),
            None => tree_name(self.get(key)?.get(..64)?),
        }
    }
}

/// Resources by key, `top` over `under`.
struct Over<'m, 't> {
    top: &'m BTreeMap<ResourceKey, Cow<'t, [u8]>>,
    under: &'m BTreeMap<ResourceKey, Cow<'t, [u8]>>,
}

impl Resources for Over<'_, '_> {
    fn keys(&self) -> Vec<ResourceKey> {
        let keys: BTreeSet<ResourceKey> = self.top.keys().chain(self.under.keys()).copied().collect();
        keys.into_iter().collect()
    }

    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        self.top
            .get(key)
            .or_else(|| self.under.get(key))
            .map(|d| Cow::Borrowed(&**d))
    }
}

/// What building a tree gives besides the package.
#[derive(Debug, Default)]
pub struct BuildReport {
    /// Resources left out as identical to the game's.
    pub omitted: usize,
    /// Sidecars to write (`Some`) or delete (`None`) in the tree, by path.
    pub sidecars: Vec<(String, Option<String>)>,
    /// Trees given a new instance: the sidecar recording it, the tree's key and name.
    pub allocated: Vec<(String, ResourceKey, String)>,
    /// Resources copied in from the bases of folders that inherit.
    pub inherited: usize,
    /// Of those, colour options re-keyed to a clone.
    pub recolored: usize,
    /// Resources an override's files build as the game has them; the package leaves them out,
    /// since the game supplies them under the same keys.
    pub unchanged: Vec<ResourceKey>,
    /// Things that build but may not be meant: forks identical to what they inherit, inherited
    /// code naming the base by GUID.
    pub warnings: Vec<Diagnostic>,
}

/// How [`build`] builds a tree.
#[derive(Default, Clone, Copy)]
pub struct BuildOptions<'a> {
    /// The game. Needed when the manifest asks for game names, by folders with an `[inherit]`
    /// table whatever the manifest's names, and by [`Built::package`] to omit unchanged
    /// resources.
    pub base: Option<&'a PackageSymbols<'a>>,
    /// Compiles `.sima` files once the `.sasm` ones are assembled; a tree with `.sima` files
    /// needs it.
    pub sima: Option<&'a dyn Sima>,
    /// The colour options folders that inherit re-key for their clone; without them a clone gets
    /// none.
    pub colours: Option<&'a ColourOptions>,
}

/// What a tree builds into.
pub struct Built<'t> {
    pub manifest: Manifest,
    /// Uncompressed: raw files as they are, `.sasm` assembled, `.sima` compiled.
    pub resources: BTreeMap<ResourceKey, Cow<'t, [u8]>>,
    /// The file each resource comes from.
    pub origin: BTreeMap<ResourceKey, &'t str>,
    pub report: BuildReport,
}

impl Built<'_> {
    /// The package of the resources, without those [`BuildReport::unchanged`] lists and, if the
    /// manifest asks, those the same as the game's; `game` is needed then.
    pub fn package(self, game: Option<&PackageSymbols>) -> Result<(PackageWriter, BuildReport)> {
        let Built {
            manifest,
            mut resources,
            mut report,
            ..
        } = self;
        let all = resources.len();
        for key in &report.unchanged {
            resources.remove(key);
        }
        if manifest.omit_unchanged {
            let game =
                game.ok_or_else(|| Diagnostic::file(MANIFEST, "asks to omit unchanged resources; the game is needed"))?;
            // Name tables the game reads only in US English are compared by those strings.
            let object_groups: HashSet<u32> = resources
                .keys()
                .filter(|k| k.type_id == TypeId::OBJD)
                .map(|k| k.group)
                .collect();
            resources.retain(|key, data| {
                game.get(key).is_none_or(|g| {
                    let g = english_only(key, &g, object_groups.contains(&key.group)).map_or(g, Cow::Owned);
                    *g != **data
                })
            });
        }
        report.omitted = all - resources.len();
        let mut writer = PackageWriter::new(manifest.index);
        for (key, data) in &resources {
            let compression = if NEVER_COMPRESSED.contains(&key.type_id) {
                Compression::None
            } else {
                Compression::RefPack
            };
            writer.add(*key, data, compression)?;
        }
        Ok((writer, report))
    }
}

/// A file of trees, `.sasm` or `.sima`.
struct SasmFile<'t> {
    path: &'t str,
    group: u32,
    text: &'t str,
    sima: bool,
    /// Names of the trees that leave out their instance, in file order.
    unnumbered: Vec<String>,
    /// Their instances once allocated.
    allocated: HashMap<Vec<u8>, u32>,
}

/// What the files of a tree hold, gathered before trees get their instances and are assembled.
#[derive(Default)]
struct Gathered<'t> {
    source: SourceResources<'t>,
    /// The file each key comes from, so no two files build the same key.
    origin: BTreeMap<ResourceKey, &'t str>,
    sasm: Vec<SasmFile<'t>>,
    /// Forms that can name trees, built once every tree has its instance.
    naming_trees: Vec<(&'t str, ResourceKey, toml::Table)>,
}

impl<'t> Gathered<'t> {
    /// Records that `path` builds `key`, refusing a key another file builds.
    fn claim(&mut self, key: ResourceKey, path: &'t str) -> Result<(), Diagnostic> {
        claim(&mut self.origin, key, path)
    }

    /// Reads one file of a group folder; `rest` is its path inside the folder.
    fn read_file(
        &mut self,
        path: &'t str,
        rest: &str,
        data: &'t [u8],
        group: u32,
        compiler: Option<&dyn Sima>,
    ) -> Result<(), Diagnostic> {
        if let Some(file) = rest.strip_prefix("raw/") {
            let key =
                parse_raw_name(file, group).ok_or_else(|| Diagnostic::file(path, "not a TYPE-INSTANCE.bin name"))?;
            self.claim(key, path)?;
            self.source.resources.insert(key, Cow::Borrowed(data));
            return Ok(());
        }
        let unknown = || {
            let message = format!("unknown file; group folders hold {}", registry::group_folder_contents());
            Diagnostic::file(path, message)
        };
        let (folder, file) = rest.split_once('/').ok_or_else(unknown)?;
        let spec = registry::by_folder(folder).ok_or_else(unknown)?;
        let extension = file.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
        if !spec.extensions.contains(&extension) {
            let message = format!("{folder}/ holds {}", registry::file_kinds(spec));
            return Err(Diagnostic::file(path, message));
        }
        match &spec.kind {
            Kind::Trees => self.read_trees(path, data, group, extension == "sima", compiler),
            // The XML can't hold the instance, so the file name does.
            Kind::Toml { .. } if extension == "xml" => {
                let token = file.split([' ', '.']).next().unwrap_or_default();
                let instance = u32::from_str_radix(token, 16).map_err(|_| {
                    Diagnostic::file(path, format!("an XML file in {folder}/ is named by its instance"))
                })?;
                let key = ResourceKey::new(spec.type_id, group, instance, 0);
                self.claim(key, path)?;
                self.source.resources.insert(key, Cow::Borrowed(data));
                Ok(())
            }
            Kind::Toml { keyed, .. } => {
                let (instance, mut table) = read_toml_form(path, data)?;
                let resource = match keyed.then(|| table.remove("resource")).flatten() {
                    Some(r) => r
                        .as_integer()
                        .and_then(|r| u32::try_from(r).ok())
                        .ok_or_else(|| Diagnostic::file(path, "`resource` is a 32-bit number"))?,
                    None => 0,
                };
                let key = ResourceKey::new(spec.type_id, group, instance, resource);
                if spec.names_trees {
                    self.claim(key, path)?;
                    self.naming_trees.push((path, key, table));
                    return Ok(());
                }
                for (key, data) in toml_resources(key, table).map_err(|e| Diagnostic::form(path, text_of(data), &e))? {
                    self.claim(key, path)?;
                    self.source.resources.insert(key, Cow::Owned(data));
                }
                Ok(())
            }
            Kind::Text { from_text, .. } => {
                let Some((instance, resource)) = parse_key_token(file) else {
                    let message = format!("{folder}/ holds {} named by their instance", registry::file_kinds(spec));
                    return Err(Diagnostic::file(path, message));
                };
                let text = std::str::from_utf8(data).map_err(|_| Diagnostic::file(path, "not UTF-8 text"))?;
                let key = ResourceKey::new(spec.type_id, group, instance, resource);
                self.claim(key, path)?;
                self.source.resources.insert(key, Cow::Owned(from_text(text)));
                Ok(())
            }
            Kind::Group => Err(unknown()),
        }
    }

    /// Reads the declarations of a `.sasm` or `.sima` file of trees.
    fn read_trees(
        &mut self,
        path: &'t str,
        data: &'t [u8],
        group: u32,
        sima: bool,
        compiler: Option<&dyn Sima>,
    ) -> Result<(), Diagnostic> {
        let text = utf8(path, data)?;
        let declared = match (sima, compiler) {
            (false, _) => declared_trees(text).map_err(|e| Diagnostic::asm(path, text, &e))?,
            (true, Some(compiler)) => compiler.declared(path, text)?,
            (true, None) => return Err(Diagnostic::file(path, "building Sima needs Plumb's Sima compiler")),
        };
        let mut unnumbered = Vec::new();
        for (instance, name) in declared {
            match instance {
                Some(instance) => {
                    let key = ResourceKey::new(TypeId::BHAV, group, instance, 0);
                    self.claim(key, path)?;
                    self.source.trees.insert(key, name);
                }
                None => {
                    let name = String::from_utf8(name)
                        .ok()
                        .filter(|n| n.bytes().all(|b| (0x20..0x7F).contains(&b)))
                        .ok_or_else(|| {
                            Diagnostic::file(path, "a tree without an instance needs a printable ASCII name")
                        })?;
                    if unnumbered.contains(&name) {
                        return Err(Diagnostic::file(
                            path,
                            format!("two trees without an instance are named {name:?}"),
                        ));
                    }
                    unnumbered.push(name);
                }
            }
        }
        self.sasm.push(SasmFile {
            path,
            group,
            text,
            sima,
            unnumbered,
            allocated: HashMap::new(),
        });
        Ok(())
    }
}

/// Records that `path` builds `key`, refusing a key another file builds.
fn claim<'t>(origin: &mut BTreeMap<ResourceKey, &'t str>, key: ResourceKey, path: &'t str) -> Result<(), Diagnostic> {
    if let Some(&other) = origin.get(&key) {
        let sources = [path, other].map(|p| p.strip_suffix(meta::SUFFIX).unwrap_or(p));
        let hint = match [path, other].iter().find(|p| p.ends_with(meta::SUFFIX)) {
            Some(sidecar) => format!(" (delete its entry in {sidecar} to allocate a new instance)"),
            None if sources.iter().any(|p| p.ends_with(".sima")) && sources.iter().any(|p| p.ends_with(".sasm")) => {
                " (a tree has one source, its .sima or its .sasm)".to_owned()
            }
            None => String::new(),
        };
        return Err(Diagnostic::file(path, format!("{other} also builds {key}{hint}")));
    }
    origin.insert(key, path);
    Ok(())
}

/// A group folder's `group.toml`.
pub(crate) struct GroupFile {
    pub group: u32,
    /// The GLOB its `semiglobal` describes.
    pub glob: Option<Resource>,
    pub inherit: Option<Inherit>,
}

/// A group folder's `group.toml`: its group and, if it inherits, its `[inherit]` table.
pub fn read_group_file(path: &str, data: &[u8]) -> Result<(u32, Option<Inherit>), Diagnostic> {
    read_group(path, data).map(|g| (g.group, g.inherit))
}

fn read_group(path: &str, data: &[u8]) -> Result<GroupFile, Diagnostic> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Group {
        group: u32,
        semiglobal: Option<toml::Value>,
        inherit: Option<RawInherit>,
    }
    let g: Group = read_toml(path, data)?;
    let inherit = match g.inherit {
        Some(raw) => Some(raw.read(path, text_of(data))?),
        None => None,
    };
    let glob = match g.semiglobal {
        Some(v) => {
            let (instance, glob) =
                forms::glob::from_value(&v).map_err(|e| Diagnostic::form(path, text_of(data), &e))?;
            Some((ResourceKey::new(TypeId::GLOB, g.group, instance, 0), glob))
        }
        None => None,
    };
    Ok(GroupFile {
        group: g.group,
        glob,
        inherit,
    })
}

/// Problems found so far; a phase that finds any ends the build after it.
#[derive(Default)]
struct Problems(Vec<Diagnostic>);

impl Problems {
    fn take<T>(&mut self, result: Result<T, Diagnostic>) -> Option<T> {
        result.map_err(|d| self.0.push(d)).ok()
    }

    fn check(&mut self) -> Result<(), Diagnostics> {
        match self.0.is_empty() {
            true => Ok(()),
            false => Err(Diagnostics(std::mem::take(&mut self.0))),
        }
    }
}

/// Reads every `group.toml` and every file of a group folder: the resources files hold before
/// trees are assembled, and the folders that inherit. Also says whether every `group.toml` and
/// tree file read, without which trees can't be given their names.
#[allow(clippy::type_complexity)]
fn gather<'t>(
    tree: &'t SourceTree,
    sima: Option<&dyn Sima>,
    problems: &mut Problems,
) -> (Gathered<'t>, Vec<(&'t str, u32, Inherit)>, bool) {
    // Group folders by path, without their group if their group.toml has problems.
    let mut groups: HashMap<&str, Option<u32>> = HashMap::new();
    let mut names_complete = true;
    let mut g = Gathered::default();
    let mut inherits = Vec::new();
    for (path, data) in &tree.files {
        if let Some(folder) = group_folder(path) {
            let read = problems.take(read_group(path, data));
            names_complete &= read.is_some();
            groups.insert(folder, read.as_ref().map(|r| r.group));
            let Some(read) = read else { continue };
            if let Some((key, glob)) = read.glob {
                g.origin.insert(key, path);
                g.source.resources.insert(key, Cow::Owned(glob));
            }
            if let Some(inherit) = read.inherit {
                inherits.push((path.as_str(), read.group, inherit));
            }
        }
    }
    for (path, data) in &tree.files {
        if path == MANIFEST || path.ends_with(meta::SUFFIX) || group_folder(path).is_some() {
            continue;
        }
        // The deepest folder above the file with a group.toml.
        let mut folders = path.rmatch_indices('/').map(|(i, _)| &path[..=i]).chain([""]);
        let Some((folder, group)) = folders.find_map(|f| Some((f, groups.get(f)?))) else {
            problems.0.push(Diagnostic::file(
                path,
                format!("not in a group folder (one with a {GROUP_FILE})"),
            ));
            continue;
        };
        // A group.toml with problems has its own diagnostic.
        if let Some(group) = *group {
            let read = g.read_file(path, &path[folder.len()..], data, group, sima);
            let trees = path.ends_with(".sasm") || path.ends_with(".sima");
            names_complete &= problems.take(read).is_some() || !trees;
        }
    }
    (g, inherits, names_complete)
}

/// What a tree's files hold, read without building it: the file each key comes from and the
/// contents of those known before trees are assembled (raw files, TOML forms other than the
/// interaction and function tables, GLOBs). Trees without an instance are left out.
#[allow(clippy::type_complexity)]
pub fn file_resources<'t>(
    tree: &'t SourceTree,
    sima: Option<&dyn Sima>,
) -> Result<(BTreeMap<ResourceKey, &'t str>, BTreeMap<ResourceKey, Vec<u8>>), Diagnostics> {
    let mut problems = Problems::default();
    let (g, _, _) = gather(tree, sima, &mut problems);
    problems.check()?;
    let resources = g
        .source
        .resources
        .into_iter()
        .map(|(k, d)| (k, d.into_owned()))
        .collect();
    Ok((g.origin, resources))
}

/// The resources a tree builds into, and the instances allocated for trees without one; turn
/// them into a package with [`Built::package`]. Fails with every problem found. Trees are
/// allocated and assembled only once every `group.toml` and `.sasm` header reads, so a broken
/// file doesn't make every call to its trees a problem too.
pub fn build<'t>(tree: &'t SourceTree, options: &BuildOptions) -> Result<Built<'t>, Diagnostics> {
    let BuildOptions { base, sima, colours } = *options;
    let game = base;
    let manifest = Manifest::of(tree)?;
    let base = match manifest.names {
        Names::Game => Some(base.ok_or_else(|| Diagnostic::file(MANIFEST, "asks for game names; the game is needed"))?),
        Names::Package => None,
    };
    let mut problems = Problems::default();
    let (mut g, inherits, names_complete) = gather(tree, sima, &mut problems);
    if !names_complete {
        problems.check()?;
    }

    let before = problems.0.len();
    let mut warnings = Vec::new();
    let inherited = materialize(&mut g, &inherits, game, colours, &mut problems, &mut warnings);
    if problems.0.len() > before {
        problems.check()?;
    }
    let mut report = allocate(tree, &mut g, base, &mut problems);
    report.inherited = inherited.iter().map(|m| m.copied).sum();
    report.recolored = inherited.iter().map(|m| m.recolored).sum();
    if problems.0.len() > before {
        problems.check()?;
    }

    let Gathered {
        mut source,
        mut origin,
        sasm,
        naming_trees,
    } = g;
    let mut names: HashMap<(u32, &[u8]), Option<u32>> = HashMap::new();
    for (key, name) in &source.trees {
        names
            .entry((key.group, name))
            .and_modify(|i| *i = None)
            .or_insert(Some(key.instance));
    }
    let mut named = Vec::new();
    for (path, key, mut table) in naming_trees {
        let built = name_trees(&mut table, key, &names).and_then(|()| toml_resources(key, table));
        named.extend(
            problems
                .take(built.map_err(|e| Diagnostic::form(path, text_of(&tree.files[path]), &e)))
                .unwrap_or_default(),
        );
    }
    drop(names);
    for (key, data) in named {
        source.resources.insert(key, Cow::Owned(data));
    }

    // Trees are built apart from the resources the names come from, which then take them in.
    let symbols = PackageSymbols::layered(&source, base);
    let mut trees: BTreeMap<ResourceKey, Cow<'t, [u8]>> = BTreeMap::new();
    for f in sasm.iter().filter(|f| !f.sima) {
        let assembled = assemble_allocated(
            f.text,
            |name| f.allocated.get(name).copied(),
            |i| symbols.for_tree(f.group, i),
        )
        .map_err(|e| Diagnostic::asm(f.path, f.text, &e));
        for a in problems.take(assembled).unwrap_or_default() {
            trees.insert(
                ResourceKey::new(TypeId::BHAV, f.group, a.instance, 0),
                Cow::Owned(a.bhav.to_bytes()),
            );
        }
    }
    let sima_files: Vec<SimaFile> = sasm
        .iter()
        .filter(|f| f.sima)
        .map(|f| SimaFile {
            path: f.path,
            group: f.group,
            text: f.text,
            allocated: &f.allocated,
        })
        .collect();
    // `read_file` refuses `.sima` files without a compiler.
    if let (false, Some(compiler)) = (sima_files.is_empty(), sima) {
        let assembled = Over {
            top: &trees,
            under: &source.resources,
        };
        let compiled = compiler.compile_warning(&sima_files, &assembled, &symbols, &mut warnings);
        for (f, compiled) in sima_files.iter().zip(compiled) {
            match compiled {
                Ok(compiled) => {
                    for (instance, data) in compiled {
                        trees.insert(ResourceKey::new(TypeId::BHAV, f.group, instance, 0), Cow::Owned(data));
                    }
                }
                Err(found) => problems.0.extend(found),
            }
        }
    }
    drop(sima_files);
    drop(symbols);
    let mut resources = source.resources;
    resources.append(&mut trees);
    problems.check()?;
    report.unchanged = check_inherited(tree, &inherited, &resources, &origin, &mut warnings);
    report.warnings = warnings;

    // Instances a sidecar keeps come from the file it sits next to.
    for path in origin.values_mut() {
        if let Some(file) = path.strip_suffix(meta::SUFFIX) {
            *path = file;
        }
    }
    Ok(Built {
        manifest,
        resources,
        origin,
        report,
    })
}

/// One folder that inherits, as the build copied its base in.
struct Materialized<'t> {
    /// Its `group.toml`.
    path: &'t str,
    group: u32,
    is_override: bool,
    /// The GUIDs of the base's tiles.
    base_guids: Vec<u32>,
    /// Inherited resources a file replaces, with what it would inherit.
    shadowed: Vec<(ResourceKey, Vec<u8>)>,
    /// The base copy of each inherited resource.
    bases: BTreeMap<ResourceKey, inherit::BaseCopy>,
    copied: usize,
    recolored: usize,
}

/// Copies every inherited resource without a file into its folder's group, after checking that
/// a clone forks each tile's OBJD and gives it a GUID the game doesn't use.
fn materialize<'t>(
    g: &mut Gathered<'t>,
    inherits: &[(&'t str, u32, Inherit)],
    game: Option<&PackageSymbols>,
    colours: Option<&ColourOptions>,
    problems: &mut Problems,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<Materialized<'t>> {
    let mut out = Vec::new();
    for &(path, group, ref inherit) in inherits {
        let Some(game) = game else {
            problems.0.push(Diagnostic::file(
                path,
                format!("inherits from {}; building it needs the game", inherit.base),
            ));
            continue;
        };
        let objd = |instance| ResourceKey::new(TypeId::OBJD, group, instance, 0);
        let clone_guid = |instance| {
            let data = g.source.resources.get(&objd(instance))?;
            Some(plumb_resources::Objd::parse(data).ok()?.guid())
        };
        let mut inheritance = match inherit::inheritance(game, colours, group, inherit, &clone_guid) {
            Ok(i) => i,
            Err(e) => {
                problems.0.push(Diagnostic::file(path, e));
                continue;
            }
        };
        if !inheritance.is_override {
            for tile in &inheritance.tiles {
                if !g.origin.contains_key(&objd(tile.instance)) {
                    problems.0.push(Diagnostic::file(
                        path,
                        format!(
                            "OBJD 0x{:04X} ({}) is inherited, so it would carry the base's GUID 0x{:08X}; fork it",
                            tile.instance, tile.filename, tile.guid
                        ),
                    ));
                }
            }
            for (key, data) in &g.source.resources {
                if key.type_id != TypeId::OBJD || key.group != group {
                    continue;
                }
                let Ok(o) = plumb_resources::Objd::parse(data) else {
                    continue;
                };
                if let Some(taken) = game.object_key(o.guid()) {
                    problems.0.push(Diagnostic::file(
                        g.origin[key],
                        format!("the GUID 0x{:08X} is the game's OBJD {taken}", o.guid()),
                    ));
                }
            }
            if colours.is_none() && inherit.recolors != Recolors::None {
                warnings.push(Diagnostic::file(
                    path,
                    "the build was given no colour options to re-key, so the clone has none",
                ));
            }
        }
        let mut m = Materialized {
            path,
            group,
            is_override: inheritance.is_override,
            base_guids: inheritance.tiles.iter().map(|t| t.guid).collect(),
            shadowed: Vec::new(),
            bases: std::mem::take(&mut inheritance.bases),
            copied: 0,
            recolored: 0,
        };
        for (key, data) in inheritance.resources {
            let recolored = usize::from(inheritance.recolored.contains_key(&key));
            match g.origin.entry(key) {
                std::collections::btree_map::Entry::Occupied(_) => {
                    m.recolored += recolored;
                    m.shadowed.push((key, data));
                }
                // An override inherits in place: the game already has these under the same keys.
                std::collections::btree_map::Entry::Vacant(_) if inheritance.is_override => {}
                std::collections::btree_map::Entry::Vacant(e) => {
                    m.copied += 1;
                    m.recolored += recolored;
                    e.insert(path);
                    g.source.resources.insert(key, Cow::Owned(data));
                }
            }
        }
        out.push(m);
    }
    out
}

/// Warns about forks identical to what they inherit, forks whose base copy has changed since
/// they were made, and a clone's trees that name its base by GUID. Returns the resources
/// overrides build as the game has them, which the game supplies in place.
fn check_inherited(
    tree: &SourceTree,
    inherited: &[Materialized],
    resources: &BTreeMap<ResourceKey, Cow<[u8]>>,
    origin: &BTreeMap<ResourceKey, &str>,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<ResourceKey> {
    let mut unchanged = Vec::new();
    for m in inherited {
        // A file is identical when every inherited resource it builds is.
        let mut files: BTreeMap<&str, bool> = BTreeMap::new();
        // The base copies of the inherited resources each file builds, in key order.
        let mut bases: BTreeMap<&str, Vec<[u8; 16]>> = BTreeMap::new();
        for (key, data) in &m.shadowed {
            let same = resources
                .get(key)
                .is_some_and(|built| **built == **data || english_only(key, data, true).is_some_and(|e| **built == *e));
            if same && m.is_override {
                unchanged.push(*key);
            }
            let identity = matches!(key.type_id, TypeId::OBJD | TypeId::GLOB | TypeId::NREF);
            let Some(file) = origin.get(key).copied() else { continue };
            if file != m.path
                && let Some(base) = m.bases.get(key)
            {
                bases.entry(file).or_default().push(base.hash);
            }
            if (identity && !m.is_override) || file == m.path {
                continue;
            }
            *files.entry(file).or_insert(true) &= same;
        }
        // A deep clone, with every part forked, is meant to be all files.
        let deep = !m.is_override && m.copied == 0;
        for (file, same) in files {
            if same && !deep {
                warnings.push(Diagnostic::file(
                    file,
                    "the same as what it inherits; revert it to inherit it again",
                ));
            }
        }
        for (file, hashes) in bases {
            let sidecar = format!("{file}{}", meta::SUFFIX);
            let Some(data) = tree.files.get(&sidecar) else { continue };
            match meta::Sidecar::parse(data) {
                Ok(meta::Sidecar { fork: Some(base), .. }) if base != inherit::fork_base(&hashes) => {
                    warnings.push(Diagnostic::file(
                        file,
                        "the base's copy has changed since this was forked; `plumb resource lineage` lists the parts that moved",
                    ));
                }
                Ok(_) => {}
                Err(e) => warnings.push(Diagnostic::file(&sidecar, format!("can't be read: {e}"))),
            }
        }
        if m.is_override {
            continue;
        }
        for (key, data) in resources {
            if key.type_id != TypeId::BHAV || key.group != m.group {
                continue;
            }
            let sites: Vec<String> = inherit::guid_sites(data, &m.base_guids)
                .into_iter()
                .map(|(node, guid)| format!("node {node} names 0x{guid:08X}"))
                .collect();
            if !sites.is_empty() {
                let file = origin.get(key).copied().unwrap_or(m.path);
                warnings.push(Diagnostic::file(
                    file,
                    format!(
                        "{} refers to the base by GUID ({}), so it still means the base",
                        resource_token(key.type_id, key.instance),
                        sites.join(", ")
                    ),
                ));
            }
        }
    }
    unchanged
}

/// Checks one file of a group folder on its own, as far as it can be without the rest of the
/// tree: that it reads and, for TOML forms other than the interaction and function tables, which
/// can name trees, that it is a valid form.
pub fn check_file(path: &str, data: &[u8]) -> Result<(), Diagnostic> {
    if group_folder(path).is_some() {
        return read_group(path, data).map(|_| ());
    }
    let mut parts = path.rsplitn(3, '/');
    let (Some(file), Some(dir)) = (parts.next(), parts.next()) else {
        return Err(Diagnostic::file(path, "not in a group folder"));
    };
    Gathered::default().read_file(path, &format!("{dir}/{file}"), data, 0, None)
}

/// The folder of a `group.toml`, with its trailing `/`, if `path` is one.
fn group_folder(path: &str) -> Option<&str> {
    path.strip_suffix(GROUP_FILE)
        .filter(|folder| folder.is_empty() || folder.ends_with('/'))
}

/// A TOML form's resources: the one it describes, and one folded into it.
fn toml_resources(key: ResourceKey, table: toml::Table) -> Result<Vec<Resource>, forms::FormError> {
    let Some(spec) = registry::spec(key.type_id) else {
        return Err(forms::FormError::new("no TOML form"));
    };
    let Kind::Toml { from_table, .. } = spec.kind else {
        return Err(forms::FormError::new("no TOML form"));
    };
    let (data, folded) = from_table(table)?;
    let folded = spec
        .folds
        .zip(folded)
        .map(|(type_id, d)| (ResourceKey { type_id, ..key }, d));
    Ok([Some((key, data))].into_iter().chain([folded]).flatten().collect())
}

/// Replaces the tree names a TTAB's `action` and `guard` or an OBJf's hooks give with the
/// instances of the trees of that name in the same group.
fn name_trees(
    table: &mut toml::Table,
    key: ResourceKey,
    names: &HashMap<(u32, &[u8]), Option<u32>>,
) -> Result<(), forms::FormError> {
    let resolve = |v: &mut toml::Value, at: &str| -> Result<(), forms::FormError> {
        if let toml::Value::String(name) = v {
            let group = group_token(key.group);
            *v = match names.get(&(key.group, name.as_bytes())) {
                Some(Some(instance)) => toml::Value::Integer((*instance).into()),
                Some(None) => {
                    let message = format!("several trees in group {group} are named {name:?}");
                    return Err(forms::FormError::at(at, message));
                }
                None => {
                    let message = format!("no tree in group {group} is named {name:?}");
                    return Err(forms::FormError::at(at, message));
                }
            };
        }
        Ok(())
    };
    let hooks: Vec<(String, &mut toml::Value)> = match key.type_id {
        TypeId::TTAB => match table.get_mut("interaction") {
            Some(toml::Value::Array(list)) => list
                .iter_mut()
                .enumerate()
                .map(|(i, v)| (format!("interaction[{i}]"), v))
                .collect(),
            _ => Vec::new(),
        },
        _ => table
            .iter_mut()
            .filter(|(k, _)| forms::objf::event_number(k).is_some())
            .map(|(k, v)| (k.clone(), v))
            .collect(),
    };
    for (at, hook) in hooks {
        match hook {
            toml::Value::Table(t) => {
                for k in ["action", "guard"] {
                    if let Some(v) = t.get_mut(k) {
                        resolve(v, &format!("{at}.{k}"))?;
                    }
                }
            }
            v => resolve(v, &at)?,
        }
    }
    Ok(())
}

/// Gives every tree without an instance the one its file's sidecar records, or else the lowest
/// free instance of its group's scope, and says which sidecars change. A file whose trees can't
/// all be given one adds a problem and keeps its sidecar.
fn allocate<'t>(
    tree: &'t SourceTree,
    g: &mut Gathered<'t>,
    base: Option<&PackageSymbols>,
    problems: &mut Problems,
) -> BuildReport {
    let mut report = BuildReport::default();
    // Instances the sidecars keep are claimed first, so new ones can't take them.
    let mut kept = Vec::new();
    for f in &g.sasm {
        let sidecar_path = tree
            .files
            .get_key_value(&format!("{}{}", f.path, meta::SUFFIX))
            .map(|(p, _)| p.as_str());
        let sidecar = match sidecar_path {
            Some(p) => match meta::Sidecar::parse(&tree.files[p]) {
                Ok(sidecar) => sidecar,
                Err(e) => {
                    problems.0.push(Diagnostic::file(p, e));
                    kept.push(None);
                    continue;
                }
            },
            None => meta::Sidecar::default(),
        };
        let taken = |instance| {
            g.origin
                .contains_key(&ResourceKey::new(TypeId::BHAV, f.group, instance, 0))
        };
        let instances = meta::match_trees(&f.unnumbered, &sidecar, taken);
        for (name, instance) in f.unnumbered.iter().zip(&instances) {
            if let (Some(instance), Some(p)) = (instance, sidecar_path) {
                let key = ResourceKey::new(TypeId::BHAV, f.group, *instance, 0);
                if problems.take(claim(&mut g.origin, key, p)).is_some() {
                    g.source.trees.insert(key, name.clone().into_bytes());
                }
            }
        }
        kept.push(Some((sidecar_path, sidecar, instances)));
    }

    let objects: HashSet<u32> = g
        .origin
        .keys()
        .filter(|k| k.type_id == TypeId::OBJD)
        .map(|k| k.group)
        .collect();
    let semiglobal_groups: HashSet<u32> = g
        .source
        .resources
        .iter()
        .filter(|(k, _)| k.type_id == TypeId::GLOB)
        .filter_map(|(_, d)| plumb_resources::Glob::parse(d).ok()?.semiglobal_group())
        .collect();
    // Each group's tree instances so far; allocating in one group adds none to another.
    let mut trees: HashMap<u32, BTreeSet<u32>> = HashMap::new();
    for key in g.origin.keys().filter(|k| k.type_id == TypeId::BHAV) {
        trees.entry(key.group).or_default().insert(key.instance);
    }
    let mut used: HashMap<u32, BTreeSet<u32>> = HashMap::new();
    'files: for (f, kept) in g.sasm.iter_mut().zip(kept) {
        let Some((sidecar_path, old, instances)) = kept else {
            continue;
        };
        if f.unnumbered.is_empty() && sidecar_path.is_none() {
            continue;
        }
        let path = sidecar_path.map_or_else(|| format!("{}{}", f.path, meta::SUFFIX), str::to_owned);
        let mut sidecar = meta::Sidecar {
            fork: old.fork.clone(),
            ..Default::default()
        };
        let mut allocated = Vec::new();
        for (name, instance) in f.unnumbered.iter().zip(instances) {
            let used = used.entry(f.group).or_insert_with(|| {
                let game = base.map(|b| b.group_keys(f.group)).unwrap_or_default();
                let game = game
                    .into_iter()
                    .filter(|k| k.type_id == TypeId::BHAV)
                    .map(|k| k.instance);
                trees
                    .remove(&f.group)
                    .unwrap_or_default()
                    .into_iter()
                    .chain(game)
                    .collect()
            });
            let instance = match instance {
                Some(instance) => instance,
                None => {
                    let scope = if f.group == GLOBAL_GROUP {
                        problems.0.push(Diagnostic::file(
                            f.path,
                            format!("global trees are shared by every object and mod; give {name:?} its instance"),
                        ));
                        continue 'files;
                    } else if objects.contains(&f.group) {
                        Scope::Private
                    } else if semiglobal_groups.contains(&f.group)
                        || base.is_some_and(|b| b.semiglobal_name(f.group).is_some())
                    {
                        Scope::Semiglobal
                    } else {
                        problems.0.push(Diagnostic::file(
                            f.path,
                            format!(
                                "group {} has no object definition and no GLOB names it, so {name:?} could be private or semi-global; give it its instance",
                                group_token(f.group)
                            ),
                        ));
                        continue 'files;
                    };
                    let range = scope.trees();
                    let Some(instance) = meta::lowest_free(range.clone(), used) else {
                        problems.0.push(Diagnostic::file(
                            f.path,
                            format!(
                                "no free {} tree instance in 0x{:04X}–0x{:04X} for {name:?}",
                                scope.name(),
                                range.start(),
                                range.end()
                            ),
                        ));
                        continue 'files;
                    };
                    let key = ResourceKey::new(TypeId::BHAV, f.group, instance, 0);
                    if problems.take(claim(&mut g.origin, key, f.path)).is_none() {
                        continue 'files;
                    }
                    g.source.trees.insert(key, name.clone().into_bytes());
                    allocated.push((path.clone(), key, name.clone()));
                    instance
                }
            };
            used.insert(instance);
            f.allocated.insert(name.clone().into_bytes(), instance);
            sidecar.trees.insert(name.clone(), instance);
        }
        report.allocated.extend(allocated);
        let text = (!sidecar.is_empty()).then(|| sidecar.to_toml());
        if sidecar_path.is_some_and(|_| sidecar != old) || (sidecar_path.is_none() && text.is_some()) {
            report.sidecars.push((path, text));
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::LOCAL_GROUP;

    fn tree(files: &[(&str, &str)]) -> SourceTree {
        let mut tree = SourceTree::default();
        tree.files
            .insert(MANIFEST.into(), b"index = \"long\"\nnames = \"package\"\n".to_vec());
        tree.files
            .insert(format!("o/{GROUP_FILE}"), b"group = 0xFFFFFFFF\n".to_vec());
        tree.files.insert(
            "o/objd/1.toml".into(),
            b"instance = 0x41A7\nversion = 0x8C\ntype = \"normal\"\nguid = 1\n".to_vec(),
        );
        for (path, text) in files {
            tree.files.insert(format!("o/{path}"), text.as_bytes().to_vec());
        }
        tree
    }

    const NEW_TREES: &str =
        "bhav \"Hello\" { local[0] = 1 -> true else true }\nbhav \"Hello - Test\" { local[0] = 1 -> true else true }\n";

    #[test]
    fn allocates_instances_and_records_them() {
        let ttab = "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = \"Hello\"\nguard = \"Hello - Test\"\n";
        let mut t = tree(&[
            (
                "bhav/1000 init.sasm",
                "bhav 0x1000 \"Init\" { call private \"Hello\" () -> true else true }",
            ),
            ("bhav/hello.sasm", NEW_TREES),
            ("ttab/81.toml", ttab),
        ]);
        let built = build(&t, &BuildOptions::default()).unwrap();
        let key = |i| ResourceKey::new(TypeId::BHAV, LOCAL_GROUP, i, 0);
        assert!(built.resources.contains_key(&key(0x1001)) && built.resources.contains_key(&key(0x1002)));
        let ttab =
            plumb_resources::Ttab::parse(&built.resources[&ResourceKey::new(TypeId::TTAB, LOCAL_GROUP, 0x81, 0)]);
        let plumb_resources::ttab::TtabBody::Table(table) = ttab.unwrap().body else {
            panic!("no table");
        };
        assert_eq!(
            (table.interactions[0].action, table.interactions[0].guard),
            (0x1001, 0x1002)
        );
        let (path, text) = &built.report.sidecars[0];
        assert_eq!(path, "o/bhav/hello.sasm.meta");
        assert!(text.as_ref().unwrap().contains("\"Hello - Test\" = 0x1002"));

        // The sidecar keeps the instances, and the one renamed tree keeps its own.
        t.files.insert(path.clone(), text.clone().unwrap().into_bytes());
        t.files.insert(
            "o/bhav/hello.sasm".into(),
            NEW_TREES.replace("Hello - Test", "Hello - Guard").into_bytes(),
        );
        t.files
            .insert("o/ttab/81.toml".into(), b"instance = 0x81\nformat = 0x54\n".to_vec());
        let again = build(&t, &BuildOptions::default()).unwrap();
        assert!(again.report.allocated.is_empty());
        let (_, text) = &again.report.sidecars[0];
        assert!(
            text.as_ref().unwrap().contains("\"Hello - Guard\" = 0x1002"),
            "renamed: {text:?}"
        );

        // A copy of the file with its sidecar claims the same instances.
        t.files.insert("o/bhav/copy.sasm".into(), NEW_TREES.as_bytes().to_vec());
        t.files.insert("o/bhav/copy.sasm.meta".into(), t.files[path].clone());
        let err = build(&t, &BuildOptions::default()).err().unwrap().to_string();
        assert!(err.contains("also builds") && err.contains("delete its entry"), "{err}");
    }

    #[test]
    fn reports_every_problem_with_its_place() {
        let t = tree(&[
            ("bhav/1000 a.sasm", "bhav 0x1000 \"A\" {\n    local[0] = 1 ->\n}\n"),
            ("str/12d.toml", "instance = 0x12D\r\nformat = \r\n"),
            ("raw/nonsense.bin", ""),
        ]);
        let err = build(&t, &BuildOptions::default()).err().unwrap();
        let found: Vec<_> = err
            .0
            .iter()
            .map(|d| (d.file.as_str(), d.at.as_ref().map(|a| a.line)))
            .collect();
        let expected = [
            ("o/raw/nonsense.bin", None),
            ("o/str/12d.toml", Some(2)),
            ("o/bhav/1000 a.sasm", Some(3)),
        ];
        assert_eq!(found, expected, "{err}");

        // A broken .sasm header stops the build before trees are assembled.
        let t = tree(&[
            (
                "bhav/1000 a.sasm",
                "bhav 0x1000 \"A\" { call private \"B\" () -> true else true }\n",
            ),
            ("bhav/1001 b.sasm", "bhav 0x1001 \"B {\n"),
        ]);
        let err = build(&t, &BuildOptions::default()).err().unwrap();
        assert_eq!(err.0.len(), 1, "{err}");
        assert_eq!(err.0[0].file, "o/bhav/1001 b.sasm");

        assert_eq!(built_origin(&tree(&[])), [("o/objd/1.toml", TypeId::OBJD)]);
    }

    #[test]
    fn form_problems_point_at_their_key() {
        let ttab =
            "instance = 0x81\nformat = 0x54\n[[interaction]]\naction = 0x1000\n[[interaction]]\naction = \"Nope\"\n";
        let mut t = tree(&[("ttab/81.toml", ttab)]);
        let err = build(&t, &BuildOptions::default()).err().unwrap();
        let at = err.0[0].at.as_ref().expect("located");
        assert_eq!(&ttab[at.span.clone()], "\"Nope\"", "{err}");

        let objd = "instance = 0x41A7\nversion = 0x8C\ntype = \"normal\"\nguid = 1\nprice = \"cheap\"\n";
        t.files.insert("o/objd/1.toml".into(), objd.as_bytes().to_vec());
        let err = build(&t, &BuildOptions::default()).err().unwrap();
        let at = err.0[0].at.as_ref().expect("located");
        assert_eq!((at.line, &objd[at.span.clone()]), (5, "\"cheap\""), "{err}");
    }

    fn built_origin(t: &SourceTree) -> Vec<(&str, TypeId)> {
        let built = build(t, &BuildOptions::default()).unwrap();
        built.origin.iter().map(|(k, p)| (*p, k.type_id)).collect()
    }

    #[test]
    fn files_belong_to_the_deepest_group_folder() {
        let mut t = tree(&[("inner/group.toml", "group = 0x7F000002\n")]);
        t.files.insert("o/inner/raw/BINX-00000001.bin".into(), Vec::new());
        t.files.insert("o/raw/BINX-00000001.bin".into(), Vec::new());
        let (origin, _) = file_resources(&t, None).unwrap();
        let groups: Vec<_> = origin
            .iter()
            .filter(|(k, _)| k.type_id == TypeId::fourcc(b"BINX"))
            .map(|(k, p)| (k.group, *p))
            .collect();
        assert_eq!(
            groups,
            [
                (0x7F00_0002, "o/inner/raw/BINX-00000001.bin"),
                (LOCAL_GROUP, "o/raw/BINX-00000001.bin")
            ]
        );
        t.files.insert("loose.txt".into(), Vec::new());
        let err = file_resources(&t, None).err().unwrap().to_string();
        assert!(err.contains("not in a group folder"), "{err}");
    }

    #[test]
    fn global_trees_need_their_instance() {
        let mut t = tree(&[]);
        t.files.insert(
            format!("g/{GROUP_FILE}"),
            format!("group = 0x{GLOBAL_GROUP:08X}\n").into_bytes(),
        );
        t.files.insert("g/bhav/x.sasm".into(), NEW_TREES.as_bytes().to_vec());
        let err = build(&t, &BuildOptions::default()).err().unwrap().to_string();
        assert!(err.contains("global trees"), "{err}");
    }

    #[test]
    fn declared_trees_skip_bodies() {
        let src = "bhav 0x1001 \"A {\" {\n    call private \"B }\" () // }\n}\nbhav 0x1002 \"B }\" {\n}\n";
        let trees = declared_trees(src).unwrap();
        assert_eq!(
            trees,
            vec![(Some(0x1001), b"A {".to_vec()), (Some(0x1002), b"B }".to_vec())]
        );
    }
}
