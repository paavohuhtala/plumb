//! Package → source tree, and any one resource → its file in one.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Result, anyhow, bail};
use plumb_core::dbpf::Anomaly;
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::cpf::Value as CpfValue;
use plumb_resources::str::is_english_only_table;
use plumb_resources::{Bhav, Cpf, StrTable};
use simantics_asm::{Context, assemble_with, disassemble, forms};

use crate::build::build_resources_with;
use crate::diag::Diagnostics;
use crate::naming::{group_folder, group_toml, instance_token, keyed_file, raw_name, text_file};
use crate::sima::Sima;
use crate::symbols::{PackageSymbols, Resources, tree_name};
use crate::tree::{GROUP_FILE, MANIFEST, Manifest, Names, SourceTree};
use crate::{NREF, TOML_FORMS};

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

/// Unpacks `package`. With a `base`, names resolve against it too and the manifest says so.
pub fn unpack(package: &Package, base: Option<&PackageSymbols>) -> Result<Unpacked> {
    unpack_groups(package, base, None)
}

/// Like [`unpack`], only the resources of `groups` if given.
pub fn unpack_groups(package: &Package, base: Option<&PackageSymbols>, only: Option<&[u32]>) -> Result<Unpacked> {
    unpack_with(package, base, only, None)
}

/// Like [`unpack_groups`], writing each BHAV as `.sima` instead of `.sasm` when `sima` is given
/// and the tree builds back from it to an equivalent tree ([`prefer_sima`]).
pub fn unpack_with(
    package: &Package,
    base: Option<&PackageSymbols>,
    only: Option<&[u32]>,
    sima: Option<&dyn Sima>,
) -> Result<Unpacked> {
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
    let mut written = HashSet::new();
    let mut paths = HashMap::new();
    let mut trees = Vec::new();
    for group in layout.groups() {
        let group_file = layout.group_file(package, group);
        written.extend(group_file.holds.iter().copied());
        let mut files = vec![group_file];
        for &key in layout.keys(group) {
            if written.contains(&key) {
                continue;
            }
            let file = match layout.resource_file(package, &symbols, key) {
                Some(file) => file,
                None => {
                    // Reading it again gives the reason.
                    let entry = package.find(&key).ok_or_else(|| anyhow!("{key} is missing"))?;
                    package.read(entry)?;
                    bail!("{key} can't be read");
                }
            };
            written.extend(file.holds.iter().copied());
            files.push(file);
        }
        for file in files {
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
        match build_resources_with(tree, base, Some(compiler)) {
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
    /// A BHAV as `.sasm`; [`unpack_with`] may write it as `.sima` instead.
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
            TypeId::TRCN => Some(TypeId::BCON),
            t if t == NREF => Some(TypeId::OBJD),
            _ => None,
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
        let file = |path, data, form, holds| ResourceFile {
            path,
            data,
            form,
            holds,
            english_only,
        };

        let mut why = None;
        if key.type_id == TypeId::BHAV && key.resource == 0 {
            match bhav_text(symbols, key, &data) {
                Ok((name, text)) => {
                    let path = text_file(&g.folder, "bhav", key.instance, &name.unwrap_or_default(), "sasm");
                    return Some(file(path, text.into_bytes(), Form::Sasm, vec![key]));
                }
                Err(e) => why = Some(e),
            }
        }
        if key.type_id == TypeId::MMAT
            && let Some((path, text)) = mmat_file(&g.folder, key, &data)
        {
            return Some(file(path, text, Form::Toml, vec![key]));
        }
        if key.type_id == TypeId::TXMT {
            match txmt_file(&g.folder, key, &data) {
                Some((path, text)) => return Some(file(path, text, Form::Toml, vec![key])),
                None => why = Some("no exact TOML form".to_owned()),
            }
        }
        if key.type_id == TypeId::LIGHTING_SCRIPT {
            match forms::lighting::to_text(&data) {
                Some(text) => {
                    let path = keyed_file(&g.folder, "lighting", key, "", "txt");
                    return Some(file(path, text.into_bytes(), Form::Text, vec![key]));
                }
                None => why = Some("not UTF-8 text with CRLF line endings".to_owned()),
            }
        }
        if let Some((_, dir)) = TOML_FORMS.iter().find(|(t, _)| *t == key.type_id)
            && key.resource == 0
        {
            let mut holds = vec![key];
            let form = match key.type_id {
                TypeId::BCON => {
                    let trcn_key = ResourceKey {
                        type_id: TypeId::TRCN,
                        ..key
                    };
                    let trcn = resources.get(&trcn_key);
                    forms::bcon::to_toml(&data, trcn.as_deref()).map(|(text, holds_trcn)| {
                        if holds_trcn {
                            holds.push(trcn_key);
                        }
                        text
                    })
                }
                TypeId::OBJD => {
                    let nref_key = ResourceKey { type_id: NREF, ..key };
                    let nref = resources.get(&nref_key);
                    forms::objd::to_toml(&data, nref.as_deref()).inspect(|_| {
                        if nref.is_some() {
                            holds.push(nref_key);
                        }
                    })
                }
                TypeId::OBJF => {
                    let names = symbols.for_object(key.group);
                    forms::objf::to_toml(&data, &|i| names.tree(i).map(str::to_owned))
                }
                TypeId::TPRP => forms::tprp::to_toml(&data),
                TypeId::SLOT => forms::slot::to_toml(&data),
                TypeId::FWAV => forms::fwav::to_toml(&data),
                TypeId::TTAB => {
                    let names = symbols.for_object(key.group);
                    let menu = menu_strings(
                        resources,
                        ResourceKey {
                            type_id: TypeId::TTAS,
                            ..key
                        },
                    );
                    let notes = forms::ttab::Notes {
                        menu: &|i| menu.get(i as usize).cloned(),
                        tree: &|i| names.tree(i).map(str::to_owned),
                    };
                    forms::ttab::to_toml(&data, &notes)
                }
                _ => forms::str::to_toml(&data),
            };
            match form {
                Some(text) => {
                    let mut name = data.first_chunk().map(filename_text).unwrap_or_default();
                    // Sound references are named by the sound they name.
                    if key.type_id == TypeId::FWAV && name.is_empty() {
                        let sound = data.get(64..).unwrap_or_default();
                        name =
                            String::from_utf8_lossy(sound.split(|&b| b == 0).next().unwrap_or_default()).into_owned();
                    }
                    // Labels are usually unnamed; their tree's name says which they are.
                    if key.type_id == TypeId::TPRP && name.is_empty() {
                        let bhav = ResourceKey::new(TypeId::BHAV, key.group, key.instance, 0);
                        name = resources
                            .get(&bhav)
                            .and_then(|d| d.first_chunk().map(filename_text))
                            .unwrap_or_default();
                    }
                    let path = text_file(&g.folder, dir, key.instance, &name, "toml");
                    let text = format!("instance = 0x{}\n{text}", instance_token(key.instance));
                    return Some(file(path, text.into_bytes(), Form::Toml, holds));
                }
                None => why = Some("no exact TOML form".to_owned()),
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
        let path = format!("{}/raw/{name}", g.folder);
        Some(file(path, data.into_owned(), Form::Raw(why), vec![key]))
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

/// The `mmat/` file of a material override: its TOML form, named after its `name` property, or
/// the XML of an XML property set verbatim. `None` for anything else, which stays raw.
pub fn mmat_file(folder: &str, key: ResourceKey, data: &[u8]) -> Option<(String, Vec<u8>)> {
    if key.resource != 0 {
        return None;
    }
    if let Some(text) = forms::cpf::to_toml(data) {
        let name = match Cpf::parse(data).ok()?.get("name") {
            Some(CpfValue::String(s)) => String::from_utf8_lossy(s).into_owned(),
            _ => String::new(),
        };
        let text = format!("instance = 0x{}\n{text}", instance_token(key.instance));
        return Some((
            text_file(folder, "mmat", key.instance, &name, "toml"),
            text.into_bytes(),
        ));
    }
    let xml = data.starts_with(b"<?xml") && matches!(Cpf::parse(data), Ok(Cpf::Opaque(_)));
    xml.then(|| (text_file(folder, "mmat", key.instance, "", "xml"), data.to_vec()))
}

/// The `txmt/` file of a material: its TOML form, named after the material.
pub fn txmt_file(folder: &str, key: ResourceKey, data: &[u8]) -> Option<(String, Vec<u8>)> {
    let text = forms::txmt::to_toml(data)?;
    let name = plumb_resources::txmt::Material::parse(data).ok()?.name;
    // `chair_base_txmt` and `##0x1c050000!chair_base_txmt` are named `chair-base`.
    let name = String::from_utf8_lossy(&name);
    let name = name.rsplit('!').next().unwrap_or_default();
    let name = name.strip_suffix("_txmt").unwrap_or(name);
    let mut head = format!("instance = 0x{}\n", instance_token(key.instance));
    if key.resource != 0 {
        head += &format!("resource = 0x{:08X}\n", key.resource);
    }
    Some((
        keyed_file(folder, "txmt", key, name, "toml"),
        (head + &text).into_bytes(),
    ))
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
        let (writer, _) = build(&tree, None).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        let unpacked = unpack(&package, None).unwrap();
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
        let (writer, _) = build(&tree, None).unwrap();
        let bytes = writer.write().unwrap();
        let package = Package::parse(bytes.clone()).unwrap();
        let unpacked = unpack(&package, None).unwrap();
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
        let (rebuilt, _) = build(&unpacked.tree, None).unwrap();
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
        let err = unpack(&package, None).unwrap_err();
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
        let (writer, _) = build(&tree, None).unwrap();
        let package = Package::parse(writer.write().unwrap()).unwrap();
        let entry = package.entries_of_type(TypeId::LIGHTING_SCRIPT).next().unwrap();
        assert_eq!(&*package.read(entry).unwrap(), script.replace('\n', "\r\n").as_bytes());
        let unpacked = unpack(&package, None).unwrap();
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
