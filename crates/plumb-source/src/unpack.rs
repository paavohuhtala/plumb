//! Package → source tree, and any one resource → its file in one.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use plumb_core::dbpf::Anomaly;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::str::is_english_only_table;
use plumb_resources::{Bhav, Cpf, StrTable};
use rayon::prelude::*;
use simantics_asm::forms::{self, ttab::Notes};
use simantics_asm::{Context, assemble_with, disassemble};

use crate::build::{BuildOptions, build};
use crate::diag::Diagnostics;
use crate::naming::{group_folder, group_toml, instance_token, keyed_file, raw_name, text_file};
use crate::registry::{self, FormSpec, Kind};
use crate::sima::Sima;
use crate::symbols::{PackageSymbols, Resources, tree_name};
use crate::tree::{GROUP_FILE, MANIFEST, Manifest, Names, SourceTree};

/// What [`unpack`] wrote.
#[derive(Debug, Default)]
pub struct Unpacked {
    pub tree: SourceTree,
    /// BHAVs written as `.sasm`.
    pub sasm: usize,
    /// BHAVs written as `.sima`.
    pub sima: usize,
    /// With Sima, the BHAVs kept as `.sasm`, with why.
    pub kept_sasm: Vec<(ResourceKey, String)>,
    /// Resources written in a TOML form or as other text.
    pub toml: usize,
    /// Resources with a text form kept raw because their text didn't read back to the same
    /// bytes, with why.
    pub kept_raw: Vec<(ResourceKey, String)>,
    /// Name tables whose other languages were left out, since the game reads only US English.
    pub english_only: usize,
}

/// How [`unpack`] unpacks a package.
#[derive(Default, Clone, Copy)]
pub struct UnpackOptions<'a> {
    /// Names resolve against it too, and the manifest says so.
    pub base: Option<&'a PackageSymbols<'a>>,
    /// Only the resources of these groups.
    pub groups: Option<&'a [u32]>,
    /// Writes each BHAV as `.sima` instead of `.sasm` where the tree builds back from it to an
    /// equivalent tree ([`to_sima`]).
    pub sima: Option<&'a dyn Sima>,
}

/// Unpacks `package` into a source tree.
pub fn unpack(package: &Package, options: &UnpackOptions) -> Result<Unpacked> {
    let UnpackOptions {
        base,
        groups: only,
        sima,
    } = *options;
    if let Some(Anomaly::DuplicateKey(key)) = package.anomalies.iter().find(|a| matches!(a, Anomaly::DuplicateKey(_))) {
        bail!("{key} occurs twice; a source tree holds one resource per key");
    }
    package.check_budget()?;
    let symbols = PackageSymbols::layered(package, base);
    let layout = Layout::new(package, &symbols, only);

    let mut out = Unpacked::default();
    let manifest = Manifest {
        index: package.header.index_format(),
        names: if base.is_some() { Names::Game } else { Names::Package },
        omit_unchanged: false,
    };
    out.tree
        .files
        .insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    let mut paths = HashMap::new();
    let mut trees = Vec::new();
    // Groups are written apart, since no file holds resources of another group.
    let groups: Vec<u32> = layout.groups().collect();
    let files: Vec<Result<Vec<ResourceFile>>> = groups
        .par_iter()
        .map(|&group| layout.group_files(package, &symbols, group))
        .collect();
    for (group, files) in groups.into_iter().zip(files) {
        for file in files? {
            let holds = match file.holds.first() {
                Some(key) => key.to_string(),
                None => format!("the group.toml of group 0x{group:08X}"),
            };
            claim_path(&mut paths, &file.path, holds)?;
            out.english_only += usize::from(file.english_only);
            match file.form {
                Form::Sasm => {
                    out.sasm += 1;
                    trees.push((file.holds[0], file.path.clone()));
                }
                Form::Toml | Form::Text => out.toml += 1,
                Form::Raw(Some(why)) => out.kept_raw.push((file.holds[0], why)),
                Form::Raw(None) | Form::Group => {}
            }
            out.tree.files.insert(file.path, file.data);
        }
    }
    if let Some(compiler) = sima {
        prefer_sima(package, &symbols, base, compiler, trees, &mut out)?;
    }
    Ok(out)
}

/// Records that `path` holds `holds`, failing if an earlier file has the same path in any case.
fn claim_path(paths: &mut HashMap<String, String>, path: &str, holds: String) -> Result<()> {
    match paths.entry(path.to_lowercase()) {
        std::collections::hash_map::Entry::Occupied(earlier) => {
            bail!("{} and {holds} would both be written to {path}", earlier.get())
        }
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(holds);
            Ok(())
        }
    }
}

/// [`to_sima`] over a package being unpacked.
fn prefer_sima(
    package: &Package,
    symbols: &PackageSymbols,
    base: Option<&PackageSymbols>,
    compiler: &dyn Sima,
    trees: Vec<(ResourceKey, String)>,
    out: &mut Unpacked,
) -> Result<()> {
    let conversion = to_sima(&mut out.tree, package, symbols, base, compiler, trees)?;
    out.sasm -= conversion.sima.len();
    out.sima += conversion.sima.len();
    out.kept_sasm.extend(conversion.kept);
    Ok(())
}

/// What [`to_sima`] did.
#[derive(Debug, Default)]
pub struct Conversion {
    /// The trees now in `.sima` files.
    pub sima: Vec<ResourceKey>,
    /// The trees that stay `.sasm`, with why.
    pub kept: Vec<(ResourceKey, String)>,
}

/// A tree being converted: its `.sasm` file and that file's sidecar as they were, and its
/// `.sima` path.
struct Pending {
    path: String,
    sasm: Vec<u8>,
    sidecar: Option<Vec<u8>>,
    sima_path: String,
}

/// Replaces each tree's `.sasm` file in `trees` (its key and path) with a `.sima` file beside
/// it, named alike, where the tree builds back from it to an equivalent tree, and deletes the
/// `.sasm` file's sidecar, since the `.sima` gives the instance. `original` holds the trees as
/// they are, with `symbols` over it. The build decides, so trees whose results depend on each
/// other are checked together; a tree that fails goes back to `.sasm`, and the rest build again.
pub fn to_sima(
    tree: &mut SourceTree,
    original: &dyn Resources,
    symbols: &PackageSymbols,
    base: Option<&PackageSymbols>,
    compiler: &dyn Sima,
    trees: Vec<(ResourceKey, String)>,
) -> Result<Conversion> {
    let keys: Vec<ResourceKey> = trees.iter().map(|(k, _)| *k).collect();
    let texts = compiler.decompile(original, symbols, &keys);
    let mut kept = Vec::new();
    let mut sima: BTreeMap<ResourceKey, Pending> = BTreeMap::new();
    for ((key, path), text) in trees.into_iter().zip(texts) {
        match text {
            Ok(text) => {
                let sasm = tree.files.remove(&path).unwrap_or_default();
                let sidecar = tree.files.remove(&format!("{path}{}", crate::meta::SUFFIX));
                let sima_path = format!("{}.sima", path.strip_suffix(".sasm").unwrap_or(&path));
                tree.files.insert(sima_path.clone(), text.into_bytes());
                // A fork's record of its base goes with it.
                let fork = sidecar
                    .as_deref()
                    .and_then(|s| crate::meta::Sidecar::parse(s).ok())
                    .and_then(|s| s.fork);
                if let Some(base) = fork {
                    let record = crate::meta::Sidecar::fork(base).to_toml().into_bytes();
                    tree.files.insert(format!("{sima_path}{}", crate::meta::SUFFIX), record);
                }
                sima.insert(
                    key,
                    Pending {
                        path,
                        sasm,
                        sidecar,
                        sima_path,
                    },
                );
            }
            Err(why) => kept.push((key, why)),
        }
    }
    loop {
        let mut failed: BTreeMap<ResourceKey, String> = BTreeMap::new();
        let options = BuildOptions {
            base,
            sima: Some(compiler),
            ..BuildOptions::default()
        };
        match build(tree, &options) {
            Err(Diagnostics(found)) => {
                for d in found {
                    match sima.iter().find(|(_, p)| p.sima_path == d.file) {
                        Some((key, _)) => {
                            failed.entry(*key).or_insert_with(|| d.to_string());
                        }
                        None => bail!("the tree doesn't build: {d}"),
                    }
                }
            }
            Ok(built) => {
                for key in sima.keys() {
                    let why = match built.resources.get(key) {
                        Some(data) => compiler.equivalent(original, symbols, *key, data).err(),
                        None => Some("doesn't build".to_owned()),
                    };
                    if let Some(why) = why {
                        failed.insert(*key, why);
                    }
                }
            }
        }
        if failed.is_empty() {
            break;
        }
        for (key, why) in failed {
            if let Some(p) = sima.remove(&key) {
                tree.files.remove(&p.sima_path);
                tree.files.remove(&format!("{}{}", p.sima_path, crate::meta::SUFFIX));
                if let Some(sidecar) = p.sidecar {
                    tree.files.insert(format!("{}{}", p.path, crate::meta::SUFFIX), sidecar);
                }
                tree.files.insert(p.path, p.sasm);
                kept.push((key, why));
            }
        }
    }
    Ok(Conversion {
        sima: sima.into_keys().collect(),
        kept,
    })
}

/// Where each group of a set of resources goes in a source tree. The folders depend only on
/// the set, so the same resources always get the same layout, whether they are one package or
/// the whole game.
pub struct Layout {
    groups: BTreeMap<u32, Group>,
}

struct Group {
    folder: String,
    /// The object or semi-global the folder is named after.
    name: Option<String>,
    /// Sorted.
    keys: Vec<ResourceKey>,
}

/// One file of a source tree, made from the resources it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceFile {
    /// The path in the tree.
    pub path: String,
    pub data: Vec<u8>,
    pub form: Form,
    /// The resources in the file: the one asked for and those folded into it (a BCON's TRCN, an
    /// OBJD's NREF, a group's GLOB in its `group.toml`).
    pub holds: Vec<ResourceKey>,
    /// A name table that keeps only its US English strings.
    pub english_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// A BHAV as `.sasm`; [`unpack`] may write it as `.sima` instead.
    Sasm,
    /// A TOML form, or a material override's XML.
    Toml,
    /// Text kept as it is but for line endings: a lighting script.
    Text,
    /// Under `raw/`, with why its text form didn't fit if it has one.
    Raw(Option<String>),
    /// A `group.toml`.
    Group,
}

impl Layout {
    /// The layout of `resources`, or of only the groups `only` lists.
    pub fn new(resources: &dyn Resources, symbols: &PackageSymbols, only: Option<&[u32]>) -> Self {
        let mut keys: BTreeMap<u32, Vec<ResourceKey>> = BTreeMap::new();
        for key in resources.keys() {
            if key.type_id != TypeId::DIR && only.is_none_or(|o| o.contains(&key.group)) {
                keys.entry(key.group).or_default().push(key);
            }
        }
        let mut folders = HashSet::new();
        let groups = keys
            .into_iter()
            .map(|(group, mut keys)| {
                keys.sort();
                let (named, name) = group_folder(resources, symbols, group, &keys);
                // A taken name gets the group, then a count, until it is free.
                let mut folder = named.clone();
                let mut tries = 1;
                while !folders.insert(folder.clone()) {
                    tries += 1;
                    folder = match tries {
                        2 => format!("{named}-{group:08x}"),
                        n => format!("{named}-{group:08x}-{}", n - 1),
                    };
                }
                (group, Group { folder, name, keys })
            })
            .collect();
        Self { groups }
    }

    pub fn groups(&self) -> impl Iterator<Item = u32> + '_ {
        self.groups.keys().copied()
    }

    /// A group's folder, without a trailing `/`.
    pub fn folder(&self, group: u32) -> Option<&str> {
        Some(&self.groups.get(&group)?.folder)
    }

    /// A group's resources, sorted.
    pub fn keys(&self, group: u32) -> &[ResourceKey] {
        self.groups.get(&group).map_or(&[], |g| &g.keys)
    }

    /// Every file of a group as [`unpack`] writes them, its `group.toml` first; fails on a
    /// resource that can't be read.
    fn group_files(&self, package: &Package, symbols: &PackageSymbols, group: u32) -> Result<Vec<ResourceFile>> {
        let group_file = self.group_file(package, group);
        let mut written: HashSet<ResourceKey> = group_file.holds.iter().copied().collect();
        let mut files = vec![group_file];
        for &key in self.keys(group) {
            if written.contains(&key) {
                continue;
            }
            let Some(file) = self.resource_file(package, symbols, key) else {
                // Reading it again gives the reason.
                let entry = package.find(&key).ok_or_else(|| anyhow!("{key} is missing"))?;
                package.read(entry)?;
                bail!("{key} can't be read");
            };
            written.extend(file.holds.iter().copied());
            files.push(file);
        }
        Ok(files)
    }

    /// A group's `group.toml`, holding its GLOB if it has the one a `semiglobal` key can say.
    pub fn group_file(&self, resources: &dyn Resources, group: u32) -> ResourceFile {
        let g = &self.groups[&group];
        let glob = self.semiglobal(resources, group);
        let semiglobal = glob.as_ref().map(|(_, text)| text.as_str());
        ResourceFile {
            path: format!("{}/{GROUP_FILE}", g.folder),
            data: group_toml(group, g.name.as_deref(), semiglobal).into_bytes(),
            form: Form::Group,
            holds: glob.map(|(key, _)| key).into_iter().collect(),
            english_only: false,
        }
    }

    /// A group's GLOB and its `semiglobal` value, if it has exactly one and a value can say it.
    fn semiglobal(&self, resources: &dyn Resources, group: u32) -> Option<(ResourceKey, String)> {
        let mut globs = self.keys(group).iter().filter(|k| k.type_id == TypeId::GLOB);
        match (globs.next(), globs.next()) {
            (Some(&key), None) if key.resource == 0 => {
                Some((key, forms::glob::to_value(key.instance, &resources.get(&key)?)?))
            }
            _ => None,
        }
    }

    /// The file `key` is written to and what it holds, as [`unpack`] writes it; `None` if the
    /// resource is not in the layout or can't be read.
    pub fn resource_file(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        key: ResourceKey,
    ) -> Option<ResourceFile> {
        let g = self.groups.get(&key.group)?;
        let has = |key: &ResourceKey| g.keys.binary_search(key).is_ok();
        if !has(&key) {
            return None;
        }
        // Folded resources are written with the one that holds them, if it does.
        let holder = match key.type_id {
            TypeId::GLOB => {
                if self
                    .semiglobal(resources, key.group)
                    .is_some_and(|(glob, _)| glob == key)
                {
                    return Some(self.group_file(resources, key.group));
                }
                None
            }
            t => registry::holder(t),
        };
        if let Some(type_id) = holder
            && let holder = (ResourceKey { type_id, ..key })
            && has(&holder)
            && let Some(file) = self.resource_file(resources, symbols, holder)
            && file.holds.contains(&key)
        {
            return Some(file);
        }
        let data = resources.get(&key)?;
        let object_group = g.keys.iter().any(|k| k.type_id == TypeId::OBJD);
        let english = english_only(&key, &data, object_group).filter(|e| *e != *data);
        let english_only = english.is_some();
        let data = english.map_or(data, Cow::Owned);

        let mut why = None;
        if let Some(spec) = registry::spec(key.type_id) {
            match text_form(resources, symbols, &g.folder, spec, key, &data) {
                Ok(Some((path, data, form, holds))) => {
                    return Some(ResourceFile {
                        path,
                        data,
                        form,
                        holds,
                        english_only,
                    });
                }
                Ok(None) => {}
                Err(e) => why = Some(e),
            }
        }
        // Two FourCCs that differ only in case would share a file on Windows; the first in key
        // order keeps its FourCC.
        let name = raw_name(key, false);
        let clash = g
            .keys
            .iter()
            .take_while(|k| **k != key)
            .any(|k| raw_name(*k, false).eq_ignore_ascii_case(&name));
        let name = if clash { raw_name(key, true) } else { name };
        Some(ResourceFile {
            path: format!("{}/raw/{name}", g.folder),
            data: data.into_owned(),
            form: Form::Raw(why),
            holds: vec![key],
            english_only,
        })
    }
}

/// A file's path, contents, form and the resources it holds.
type TextFile = (String, Vec<u8>, Form, Vec<ResourceKey>);

/// The text file of `key` in its form `spec`: `Ok(None)` if the form doesn't hold resources with
/// its resource ID, and why not if the text wouldn't read back to the same bytes.
fn text_form(
    resources: &dyn Resources,
    symbols: &PackageSymbols,
    folder: &str,
    spec: &FormSpec,
    key: ResourceKey,
    data: &[u8],
) -> Result<Option<TextFile>, String> {
    match &spec.kind {
        Kind::Trees if key.resource == 0 => {
            let (name, text) = bhav_text(symbols, key, data)?;
            let path = text_file(folder, spec.folder, key.instance, &name.unwrap_or_default(), "sasm");
            Ok(Some((path, text.into_bytes(), Form::Sasm, vec![key])))
        }
        Kind::Toml {
            keyed, to_toml, name, ..
        } if *keyed || key.resource == 0 => {
            let folded = spec.folds.map(|type_id| ResourceKey { type_id, ..key });
            let folded_data = folded.and_then(|k| resources.get(&k));
            // Names for comments, read only by the forms that show them.
            let names = OnceCell::new();
            let names = || names.get_or_init(|| symbols.for_object(key.group));
            let menu = OnceCell::new();
            let menu = || {
                menu.get_or_init(|| {
                    menu_strings(
                        resources,
                        ResourceKey {
                            type_id: TypeId::TTAS,
                            ..key
                        },
                    )
                })
            };
            let notes = Notes {
                menu: &|i| menu().get(i as usize).cloned(),
                tree: &|i| names().tree(i).map(str::to_owned),
            };
            let Some((text, holds_folded)) = to_toml(data, folded_data.as_deref(), &notes) else {
                // A property set that isn't binary may be XML, kept verbatim.
                let xml = data.starts_with(b"<?xml") && matches!(Cpf::parse(data), Ok(Cpf::Opaque(_)));
                if spec.extensions.contains(&"xml") && xml && key.resource == 0 {
                    let path = text_file(folder, spec.folder, key.instance, "", "xml");
                    return Ok(Some((path, data.to_vec(), Form::Toml, vec![key])));
                }
                return Err("no exact TOML form".to_owned());
            };
            let mut head = format!("instance = 0x{}\n", instance_token(key.instance));
            if key.resource != 0 {
                head += &format!("resource = 0x{:08X}\n", key.resource);
            }
            let path = keyed_file(folder, spec.folder, key, &name(resources, key, data), "toml");
            let holds = [Some(key), folded.filter(|_| holds_folded)]
                .into_iter()
                .flatten()
                .collect();
            Ok(Some((path, (head + &text).into_bytes(), Form::Toml, holds)))
        }
        Kind::Text { to_text, .. } => {
            let text = to_text(data).ok_or("not UTF-8 text with CRLF line endings")?;
            let path = keyed_file(folder, spec.folder, key, "", "txt");
            Ok(Some((path, text.into_bytes(), Form::Text, vec![key])))
        }
        _ => Ok(None),
    }
}

/// `data` with only its US English strings, if it is a name table the game reads only in US
/// English ([`is_english_only_table`]) and `object_group` says its group has an OBJD.
pub fn english_only(key: &ResourceKey, data: &[u8], object_group: bool) -> Option<Vec<u8>> {
    let applies = key.type_id == TypeId::STR && key.resource == 0 && is_english_only_table(key.instance);
    if !applies || !object_group {
        return None;
    }
    Some(StrTable::parse(data).ok()?.english_only()?.to_bytes())
}

/// The US English strings of a TTAs, for comments.
fn menu_strings(resources: &dyn Resources, key: ResourceKey) -> Vec<String> {
    resources
        .get(&key)
        .and_then(|d| StrTable::parse(&d).ok())
        .map(|t| {
            t.language(plumb_resources::str::DEFAULT_LANGUAGE)
                .map(|e| String::from_utf8_lossy(&e.value).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A BHAV's name and `.sasm` text, if the text assembles back to the same bytes.
fn bhav_text(symbols: &PackageSymbols, key: ResourceKey, data: &[u8]) -> Result<(Option<String>, String), String> {
    let bhav = Bhav::parse(data).map_err(|e| format!("doesn't parse: {e}"))?;
    let names = symbols.for_tree(key.group, key.instance);
    let frame = symbols.frame(key.group, key.instance);
    let text = disassemble(
        key.instance,
        &bhav,
        Context {
            symbols: &names,
            frame: &frame,
        },
    );
    let assembled =
        assemble_with(&text, |i| symbols.for_tree(key.group, i)).map_err(|e| format!("doesn't assemble: {e}"))?;
    match assembled.as_slice() {
        [a] if a.instance == key.instance && a.bhav.to_bytes() == data => {
            Ok((data.get(..64).and_then(tree_name), text))
        }
        _ => Err("assembles to different bytes".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::build;

    #[test]
    fn folded_resources_are_written_with_their_holder() {
        let mut tree = SourceTree::default();
        for (path, text) in [
            (MANIFEST, "index = \"long\"\nnames = \"package\"\n"),
            ("o/group.toml", "group = 0xFFFFFFFF\nsemiglobal = \"LampGlobals\"\n"),
            (
                "o/objd/1.toml",
                "instance = 0x41A7\nversion = 0x8C\ntype = \"normal\"\nguid = 1\n",
            ),
            (
                "o/bcon/1000.toml",
                "instance = 0x1000\nvalues = [{ value = 4, label = \"b\" }]\n",
            ),
        ] {
            tree.files.insert(path.to_owned(), text.as_bytes().to_vec());
        }
        let (writer, _) = build(&tree, &BuildOptions::default()).unwrap().package(None).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        let unpacked = unpack(&package, &UnpackOptions::default()).unwrap();
        let symbols = PackageSymbols::new(&package);
        let layout = Layout::new(&package, &symbols, None);
        let path = |type_id| {
            let key = package.entries_of_type(type_id).next().unwrap().key;
            layout.resource_file(&package, &symbols, key).unwrap().path
        };
        assert_eq!(path(TypeId::GLOB), format!("objects/local/{GROUP_FILE}"));
        assert_eq!(path(TypeId::TRCN), path(TypeId::BCON));
        assert!(unpacked.tree.files.contains_key(&path(TypeId::BCON)));
        assert_eq!(unpacked.toml, 2, "the OBJD and the BCON with its TRCN");
    }

    #[test]
    fn group_folders_stay_unique() {
        let objd =
            |name: &str| format!("instance = 0x41A7\nname = \"{name}\"\nversion = 0x8C\ntype = \"normal\"\nguid = 1\n");
        let mut tree = SourceTree::default();
        tree.files
            .insert(MANIFEST.to_owned(), b"index = \"long\"\nnames = \"package\"\n".to_vec());
        // The first group is named like the third would be renamed to.
        for (folder, group, name) in [
            ("a", 0x7F00_0001u32, "Lamp 7f000003"),
            ("b", 0x7F00_0002, "Lamp"),
            ("c", 0x7F00_0003, "Lamp"),
        ] {
            tree.files.insert(
                format!("{folder}/group.toml"),
                format!("group = 0x{group:08X}\n").into_bytes(),
            );
            tree.files
                .insert(format!("{folder}/objd/1.toml"), objd(name).into_bytes());
        }
        let (writer, _) = build(&tree, &BuildOptions::default()).unwrap().package(None).unwrap();
        let bytes = writer.write().unwrap();
        let package = Package::parse(bytes.clone()).unwrap();
        let unpacked = unpack(&package, &UnpackOptions::default()).unwrap();
        let mut groups: Vec<_> = unpacked
            .tree
            .files
            .keys()
            .filter_map(|p| p.strip_suffix(&format!("/{GROUP_FILE}")))
            .collect();
        groups.sort();
        assert_eq!(
            groups,
            ["objects/lamp", "objects/lamp-7f000003", "objects/lamp-7f000003-2"]
        );
        let (rebuilt, _) = build(&unpacked.tree, &BuildOptions::default())
            .unwrap()
            .package(None)
            .unwrap();
        assert_eq!(rebuilt.write().unwrap(), bytes);
    }

    #[test]
    fn duplicate_paths_are_refused() {
        let mut paths = HashMap::new();
        claim_path(&mut paths, "objects/lamp/objd/41A7.toml", "first".to_owned()).unwrap();
        claim_path(&mut paths, "objects/lamp/objd/41A8.toml", "second".to_owned()).unwrap();
        let err = claim_path(&mut paths, "Objects/Lamp/objd/41a7.toml", "third".to_owned()).unwrap_err();
        assert_eq!(
            err.to_string(),
            "first and third would both be written to Objects/Lamp/objd/41a7.toml"
        );
    }

    #[test]
    fn packages_over_the_budget_are_refused() {
        // A RefPack header claiming 16 MB over an empty command stream.
        let mut raw = vec![10, 0, 0, 0, 0x10, 0xFB, 0xFF, 0xFF, 0xFF, 0xFC];
        raw[0] = raw.len() as u8;
        let mut writer = plumb_core::dbpf::PackageWriter::new(plumb_core::dbpf::IndexFormat::Long);
        let key = ResourceKey::new(TypeId::BHAV, 0x7F00_0001, 0x1000, 0);
        writer.add_stored(key, &raw, Some(0xFF_FFFF)).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        let err = unpack(&package, &UnpackOptions::default()).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref(),
                Some(plumb_core::dbpf::DbpfError::OverBudget {
                    declared: 0xFF_FFFF,
                    ..
                })
            ),
            "{err}"
        );
    }

    #[test]
    fn materials_and_lighting_scripts_are_text() {
        let material = "instance = 0x012E\nresource = 0x1C050000\nname = \"##0x1c050000!chair_base_txmt\"\n";
        let script = "# lights\ncreate Five(objectlight_five)\n";
        let mut tree = SourceTree::default();
        for (path, text) in [
            (MANIFEST, "index = \"long\"\nnames = \"package\"\n"),
            ("m/group.toml", "group = 0x1C0532FA\n"),
            ("m/txmt/0000012E-1C050000 chair-base.toml", material),
            ("m/lighting/0001.txt", script),
        ] {
            tree.files.insert(path.to_owned(), text.as_bytes().to_vec());
        }
        let (writer, _) = build(&tree, &BuildOptions::default()).unwrap().package(None).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        let entry = package.entries_of_type(TypeId::LIGHTING_SCRIPT).next().unwrap();
        assert_eq!(&*package.read(entry).unwrap(), script.replace('\n', "\r\n").as_bytes());
        let unpacked = unpack(&package, &UnpackOptions::default()).unwrap();
        let file = |dir: &str| {
            let (path, data) = unpacked.tree.files.iter().find(|(p, _)| p.contains(dir)).unwrap();
            (
                path.rsplit('/').next().unwrap().to_owned(),
                String::from_utf8(data.clone()).unwrap(),
            )
        };
        assert_eq!(
            file("/txmt/"),
            ("0000012E-1C050000 chair-base.toml".to_owned(), material.to_owned())
        );
        assert_eq!(file("/lighting/"), ("0001.txt".to_owned(), script.to_owned()));
    }
}
