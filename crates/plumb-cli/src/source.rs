//! Source trees: `plumb unpack` turns a package into one and `plumb build` turns one back into a
//! package. The layout is specified in `docs/formats/source-tree.md`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use simantics_asm::{Context, Scope, assemble_allocated, assemble_with, declared_trees, disassemble, forms};
use plumb_core::dbpf::{Anomaly, Compression, Entry, IndexFormat, PackageWriter};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::cpf::Value as CpfValue;
use plumb_resources::str::is_english_only_table;
use plumb_resources::{Bhav, Cpf, Objd, StrTable};

use crate::meta;
use crate::symbols::{GLOBAL_GROUP, PackageSymbols, Resources, tree_name};

pub const MANIFEST: &str = "package.toml";
pub(crate) const GROUP_FILE: &str = "group.toml";
/// The group a package's own resources use; the game gives every package a group of its own.
pub(crate) const LOCAL_GROUP: u32 = 0xFFFF_FFFF;
const SLUG_LEN: usize = 48;
const NREF: TypeId = TypeId::fourcc(b"NREF");

/// Types no Maxis package stores compressed; `plumb build` doesn't compress them either.
const NEVER_COMPRESSED: [TypeId; 15] = [
    NREF,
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

/// A source tree in memory: paths relative to its root, separated by `/`, to file contents.
#[derive(Debug, Default)]
pub struct SourceTree {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl SourceTree {
    /// Reads every file under `dir`, skipping files and folders whose names start with `.`.
    pub fn read(dir: &Path) -> Result<Self> {
        let mut files = BTreeMap::new();
        let walk = walkdir::WalkDir::new(dir)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for entry in walk {
            let entry = entry?;
            if entry.file_type().is_file() {
                let relative = entry.path().strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
                files.insert(relative, std::fs::read(entry.path())?);
            }
        }
        if !files.contains_key(MANIFEST) {
            bail!("{} has no {MANIFEST}", dir.display());
        }
        Ok(Self { files })
    }

    /// Writes the tree into `dir`, which must not exist or be empty.
    pub fn write(&self, dir: &Path) -> Result<()> {
        if dir.read_dir().is_ok_and(|mut d| d.next().is_some()) {
            bail!("{} is not empty", dir.display());
        }
        for (path, data) in &self.files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))?;
        }
        Ok(())
    }
}

/// Where the names in `.sasm` files come from besides the tree's own resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    /// Also the game's `objects.package`: global and semi-global trees, constants and objects.
    Game,
    /// Only the tree's own resources.
    Package,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manifest {
    pub index: IndexFormat,
    pub names: Names,
    /// Leave out of the package the resources identical to the game's objects.package.
    pub omit_unchanged: bool,
}

impl Manifest {
    pub fn to_toml(self) -> String {
        let index = match self.index {
            IndexFormat::Short => "short",
            IndexFormat::Long => "long",
        };
        let names = match self.names {
            Names::Game => "game",
            Names::Package => "package",
        };
        let mut text = format!(
            "# A Plumb source tree: `plumb build` turns it into a package.\n\
             \n\
             # DBPF index format: \"long\" stores a resource word in every key, \"short\" doesn't.\n\
             index = \"{index}\"\n\
             # Names in .sasm resolve against this tree and, with \"game\", the game's objects.package.\n\
             names = \"{names}\"\n"
        );
        if self.omit_unchanged {
            text.push_str(
                "# Leave out resources identical to the game's objects.package, so the package overrides\n\
                 # only what was edited. Installed mods are never compared against. Remove to build all.\n\
                 omit_unchanged = \"game\"\n",
            );
        }
        text
    }

    pub fn of(tree: &SourceTree) -> Result<Self> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            index: String,
            names: String,
            omit_unchanged: Option<String>,
        }
        let text = std::str::from_utf8(&tree.files[MANIFEST])?;
        let raw: Raw = toml::from_str(text).context(MANIFEST)?;
        let index = match raw.index.as_str() {
            "short" => IndexFormat::Short,
            "long" => IndexFormat::Long,
            other => bail!("{MANIFEST}: unknown index format {other:?}"),
        };
        let names = match raw.names.as_str() {
            "game" => Names::Game,
            "package" => Names::Package,
            other => bail!("{MANIFEST}: unknown names {other:?}"),
        };
        let omit_unchanged = match raw.omit_unchanged.as_deref() {
            None => false,
            Some("game") => true,
            Some(other) => bail!("{MANIFEST}: omit_unchanged can only be \"game\", not {other:?}"),
        };
        Ok(Self {
            index,
            names,
            omit_unchanged,
        })
    }
}

/// Resource types with a TOML form, and the folder their files go in.
const TOML_FORMS: [(TypeId, &str); 10] = [
    (TypeId::STR, "str"),
    (TypeId::TTAS, "ttas"),
    (TypeId::CTSS, "ctss"),
    (TypeId::BCON, "bcon"),
    (TypeId::OBJD, "objd"),
    (TypeId::TTAB, "ttab"),
    (TypeId::OBJF, "objf"),
    (TypeId::TPRP, "tprp"),
    (TypeId::SLOT, "slot"),
    (TypeId::FWAV, "fwav"),
];

/// What [`unpack`] wrote.
#[derive(Debug, Default)]
pub struct Unpacked {
    pub tree: SourceTree,
    /// BHAVs written as `.sasm`.
    pub sasm: usize,
    /// Resources written in a TOML form.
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
    if let Some(Anomaly::DuplicateKey(key)) = package.anomalies.iter().find(|a| matches!(a, Anomaly::DuplicateKey(_))) {
        bail!("{key} occurs twice; a source tree holds one resource per key");
    }
    let symbols = PackageSymbols::layered(package, base);
    let mut groups: BTreeMap<u32, Vec<_>> = BTreeMap::new();
    let wanted = |g: u32| only.is_none_or(|o| o.contains(&g));
    for e in package
        .entries
        .iter()
        .filter(|e| e.key.type_id != TypeId::DIR && wanted(e.key.group))
    {
        groups.entry(e.key.group).or_default().push(e);
    }

    let mut out = Unpacked::default();
    let manifest = Manifest {
        index: package.header.index_format(),
        names: if base.is_some() { Names::Game } else { Names::Package },
        omit_unchanged: false,
    };
    out.tree
        .files
        .insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    let mut folders = HashSet::new();
    for (&group, entries) in &groups {
        let (folder, name) = group_folder(package, &symbols, group, entries);
        let folder = if folders.insert(folder.clone()) {
            folder
        } else {
            let unique = format!("{folder}-{group:08x}");
            folders.insert(unique.clone());
            unique
        };
        // The group's GLOB goes in its group.toml.
        let mut absorbed = HashSet::new();
        let globs: Vec<_> = entries.iter().filter(|e| e.key.type_id == TypeId::GLOB).collect();
        let semiglobal = match globs.as_slice() {
            [glob] if glob.key.resource == 0 => {
                let value = forms::glob::to_value(glob.key.instance, &package.read(glob)?);
                if value.is_some() {
                    absorbed.insert(glob.key);
                }
                value
            }
            _ => None,
        };
        out.tree.files.insert(
            format!("{folder}/{GROUP_FILE}"),
            group_toml(group, name.as_deref(), semiglobal.as_deref()).into_bytes(),
        );

        let mut raw_names = HashSet::new();
        let object_group = entries.iter().any(|e| e.key.type_id == TypeId::OBJD);
        // TRCNs and NREFs last, so the BCON and OBJD forms that hold them are known.
        let held = |e: &&&Entry| e.key.type_id == TypeId::TRCN || e.key.type_id == NREF;
        let ordered = entries.iter().filter(|e| !held(e)).chain(entries.iter().filter(held));
        for entry in ordered {
            let key = entry.key;
            if absorbed.contains(&key) {
                continue;
            }
            let mut data = package.read(entry)?;
            if let Some(english) = english_only(&key, &data, object_group)
                && english != *data
            {
                data = Cow::Owned(english);
                out.english_only += 1;
            }
            if key.type_id == TypeId::BHAV && key.resource == 0 {
                match bhav_text(&symbols, key, &data) {
                    Ok((name, text)) => {
                        let file = text_file(&folder, "bhav", key.instance, &name.unwrap_or_default(), "sasm");
                        out.tree.files.insert(file, text.into_bytes());
                        out.sasm += 1;
                        continue;
                    }
                    Err(why) => out.kept_raw.push((key, why)),
                }
            }
            if key.type_id == TypeId::MMAT
                && let Some((file, text)) = mmat_file(&folder, key, &data)
            {
                out.tree.files.insert(file, text);
                out.toml += 1;
                continue;
            }
            if let Some((_, dir)) = TOML_FORMS.iter().find(|(t, _)| *t == key.type_id)
                && key.resource == 0
            {
                let form = if key.type_id == TypeId::BCON {
                    let trcn_key = ResourceKey::new(TypeId::TRCN, key.group, key.instance, 0);
                    let trcn = package.find(&trcn_key).map(|e| package.read(e)).transpose()?;
                    forms::bcon::to_toml(&data, trcn.as_deref()).map(|(text, holds_trcn)| {
                        if holds_trcn {
                            absorbed.insert(trcn_key);
                        }
                        text
                    })
                } else if key.type_id == TypeId::OBJD {
                    let nref_key = ResourceKey::new(NREF, key.group, key.instance, 0);
                    let nref = package.find(&nref_key).map(|e| package.read(e)).transpose()?;
                    forms::objd::to_toml(&data, nref.as_deref()).inspect(|_| {
                        if nref.is_some() {
                            absorbed.insert(nref_key);
                        }
                    })
                } else if key.type_id == TypeId::OBJF {
                    let names = symbols.for_object(group);
                    forms::objf::to_toml(&data, &|i| names.tree(i).map(str::to_owned))
                } else if key.type_id == TypeId::TPRP {
                    forms::tprp::to_toml(&data)
                } else if key.type_id == TypeId::SLOT {
                    forms::slot::to_toml(&data)
                } else if key.type_id == TypeId::FWAV {
                    forms::fwav::to_toml(&data)
                } else if key.type_id == TypeId::TTAB {
                    let names = symbols.for_object(group);
                    let menu = menu_strings(package, ResourceKey::new(TypeId::TTAS, group, key.instance, 0));
                    let notes = forms::ttab::Notes {
                        menu: &|i| menu.get(i as usize).cloned(),
                        tree: &|i| names.tree(i).map(str::to_owned),
                    };
                    forms::ttab::to_toml(&data, &notes)
                } else {
                    forms::str::to_toml(&data)
                };
                match form {
                    Some(text) => {
                        let mut name = data.first_chunk().map(filename_text).unwrap_or_default();
                        // Sound references are named by the sound they name.
                        if key.type_id == TypeId::FWAV && name.is_empty() {
                            let sound = data.get(64..).unwrap_or_default();
                            name = String::from_utf8_lossy(sound.split(|&b| b == 0).next().unwrap_or_default())
                                .into_owned();
                        }
                        // Labels are usually unnamed; their tree's name says which they are.
                        if key.type_id == TypeId::TPRP && name.is_empty() {
                            let bhav = ResourceKey::new(TypeId::BHAV, group, key.instance, 0);
                            name = package
                                .find(&bhav)
                                .and_then(|e| package.read(e).ok())
                                .and_then(|d| d.first_chunk().map(filename_text))
                                .unwrap_or_default();
                        }
                        let file = text_file(&folder, dir, key.instance, &name, "toml");
                        let text = format!(
                            "instance = 0x{}
{text}",
                            instance_token(key.instance)
                        );
                        out.tree.files.insert(file, text.into_bytes());
                        out.toml += 1;
                        continue;
                    }
                    None => out.kept_raw.push((key, "no exact TOML form".to_owned())),
                }
            }
            let mut file = raw_name(key, false);
            if !raw_names.insert(file.to_ascii_lowercase()) {
                // Two FourCCs that differ only in case would share a file on Windows.
                file = raw_name(key, true);
                raw_names.insert(file.to_ascii_lowercase());
            }
            out.tree.files.insert(format!("{folder}/raw/{file}"), data.into_owned());
        }
    }
    Ok(out)
}

/// `data` with only its US English strings, if it is a name table the game reads only in US
/// English ([`is_english_only_table`]) and `object_group` says its group has an OBJD.
pub(crate) fn english_only(key: &ResourceKey, data: &[u8], object_group: bool) -> Option<Vec<u8>> {
    let applies = key.type_id == TypeId::STR && key.resource == 0 && is_english_only_table(key.instance);
    if !applies || !object_group {
        return None;
    }
    Some(StrTable::parse(data).ok()?.english_only()?.to_bytes())
}

/// The US English strings of a TTAs, for comments.
fn menu_strings(package: &Package, key: ResourceKey) -> Vec<String> {
    package
        .find(&key)
        .and_then(|e| package.read(e).ok())
        .and_then(|d| StrTable::parse(&d).ok())
        .map(|t| {
            t.language(plumb_resources::str::DEFAULT_LANGUAGE)
                .map(|e| String::from_utf8_lossy(&e.value).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Instances below 0x10000 as 4 hex digits, others as 8.
pub(crate) fn instance_token(instance: u32) -> String {
    if instance <= 0xFFFF {
        format!("{instance:04X}")
    } else {
        format!("{instance:08X}")
    }
}

/// The `mmat/` file of a material override: its TOML form, named after its `name` property, or
/// the XML of an XML property set verbatim. `None` for anything else, which stays raw.
pub(crate) fn mmat_file(folder: &str, key: ResourceKey, data: &[u8]) -> Option<(String, Vec<u8>)> {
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

/// `<folder>/<dir>/<instance> <name>.<ext>`, without the name if it gives no slug.
pub(crate) fn text_file(folder: &str, dir: &str, instance: u32, name: &str, ext: &str) -> String {
    let instance = instance_token(instance);
    match slug(name) {
        s if s.is_empty() => format!("{folder}/{dir}/{instance}.{ext}"),
        s => format!("{folder}/{dir}/{instance} {s}.{ext}"),
    }
}

/// The folder a group unpacks into, and the name it was given for.
fn group_folder(
    package: &Package,
    symbols: &PackageSymbols,
    group: u32,
    entries: &[&plumb_core::dbpf::Entry],
) -> (String, Option<String>) {
    let mut objds: Vec<_> = entries.iter().filter(|e| e.key.type_id == TypeId::OBJD).collect();
    objds.sort_by_key(|e| (e.key.instance, e.key.resource));
    let named = |role: &str, name: Option<String>| {
        let folder = match name.as_deref().map(slug).filter(|s| !s.is_empty()) {
            Some(s) => format!("{role}/{s}"),
            None => format!("{role}/{}", group_token(group)),
        };
        (folder, name)
    };
    if let Some(first) = objds.first() {
        let name = package
            .read(first)
            .ok()
            .and_then(|d| Objd::parse(&d).ok())
            .map(|o| filename_text(&o.filename));
        named("objects", name)
    } else if group == GLOBAL_GROUP {
        ("global".to_owned(), Some("Global".to_owned()))
    } else if let Some(name) = symbols.semiglobal_name(group) {
        named("semiglobals", Some(name.to_owned()))
    } else {
        (format!("other/{}", group_token(group)), None)
    }
}

fn group_token(group: u32) -> String {
    if group == LOCAL_GROUP {
        "local".to_owned()
    } else {
        format!("{group:08x}")
    }
}

pub(crate) fn group_toml(group: u32, name: Option<&str>, semiglobal: Option<&str>) -> String {
    let comment = match (group, name) {
        (LOCAL_GROUP, _) => "  # the package's own group".to_owned(),
        (_, Some(name)) => format!("  # {name}"),
        _ => String::new(),
    };
    let mut text = format!("group = 0x{group:08X}{comment}\n");
    if let Some(semiglobal) = semiglobal {
        text.push_str(&format!("semiglobal = {semiglobal}\n"));
    }
    text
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

/// `TYPE-INSTANCE[-RESOURCE].bin`, TYPE being the FourCC or, if that isn't a safe file name
/// (or `hex` is set), 8 hex digits.
pub(crate) fn raw_name(key: ResourceKey, hex: bool) -> String {
    let type_token = match key.type_id.as_fourcc() {
        Some(s) if !hex && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '#' || c == '_') => s,
        _ => format!("{:08X}", key.type_id.0),
    };
    let mut name = format!("{type_token}-{:08X}", key.instance);
    if key.resource != 0 {
        name += &format!("-{:08X}", key.resource);
    }
    name + ".bin"
}

fn parse_raw_name(file: &str, group: u32) -> Option<ResourceKey> {
    let stem = file.strip_suffix(".bin")?;
    let mut parts = stem.split('-');
    let type_token = parts.next()?;
    let type_id = match type_token.len() {
        4 => TypeId::fourcc(type_token.as_bytes().try_into().ok()?),
        8 => TypeId(u32::from_str_radix(type_token, 16).ok()?),
        _ => return None,
    };
    let hex8 = |s: &str| (s.len() == 8).then(|| u32::from_str_radix(s, 16).ok()).flatten();
    let instance = hex8(parts.next()?)?;
    let resource = match parts.next() {
        Some(r) => hex8(r)?,
        None => 0,
    };
    parts
        .next()
        .is_none()
        .then_some(ResourceKey::new(type_id, group, instance, resource))
}

/// A TOML form file: its `instance` and the rest of its keys.
pub(crate) fn read_toml_form(data: &[u8]) -> Result<(u32, toml::Table)> {
    let text = std::str::from_utf8(data).context("not UTF-8")?;
    let mut table: toml::Table = toml::from_str(&forms::normalize_newlines(text))?;
    let instance = table
        .remove("instance")
        .and_then(|i| i.as_integer())
        .and_then(|i| u32::try_from(i).ok())
        .context("needs `instance`, a 32-bit number")?;
    Ok((instance, table))
}

/// Lowercase ASCII letters and digits, other runs replaced by `-`, at most [`SLUG_LEN`] long.
pub(crate) fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    s.truncate(SLUG_LEN);
    s.trim_end_matches('-').to_owned()
}

/// The resources of a tree being built: raw files, and the names of the trees its `.sasm`
/// files declare.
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

/// What building a tree gives besides the package.
#[derive(Debug, Default)]
pub struct BuildReport {
    /// Resources left out as identical to the game's.
    pub omitted: usize,
    /// Sidecars to write (`Some`) or delete (`None`) in the tree, by path.
    pub sidecars: Vec<(String, Option<String>)>,
    /// Trees given a new instance: the sidecar recording it, the tree's key and name.
    pub allocated: Vec<(String, ResourceKey, String)>,
}

/// Builds a tree into a package. `base` must be given when the manifest asks for game names or to
/// omit unchanged resources.
pub fn build(tree: &SourceTree, base: Option<&PackageSymbols>) -> Result<(PackageWriter, BuildReport)> {
    let Built {
        manifest,
        mut resources,
        mut report,
    } = build_resources(tree, base)?;
    let all = resources.len();
    if manifest.omit_unchanged {
        let game = base.ok_or_else(|| anyhow!("{MANIFEST} asks to omit unchanged resources; the game is needed"))?;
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

pub struct Built<'t> {
    pub manifest: Manifest,
    /// Uncompressed: raw files as they are, `.sasm` assembled.
    pub resources: BTreeMap<ResourceKey, Cow<'t, [u8]>>,
    pub report: BuildReport,
}

struct SasmFile<'t> {
    path: &'t str,
    group: u32,
    text: &'t str,
    /// Names of the trees that leave out their instance, in file order.
    unnumbered: Vec<String>,
    /// Their instances once allocated.
    allocated: HashMap<Vec<u8>, u32>,
}

/// Records that `path` builds `key`, refusing a key another file builds.
fn claim<'t>(origin: &mut BTreeMap<ResourceKey, &'t str>, key: ResourceKey, path: &'t str) -> Result<()> {
    if let Some(other) = origin.insert(key, path) {
        let hint = match [path, other].iter().find(|p| p.ends_with(meta::SUFFIX)) {
            Some(sidecar) => format!(" (delete its entry in {sidecar} to allocate a new instance)"),
            None => String::new(),
        };
        bail!("{path} and {other} are both {key}{hint}");
    }
    Ok(())
}

/// The resources a tree builds into, and the instances allocated for trees without one.
pub fn build_resources<'t>(tree: &'t SourceTree, base: Option<&PackageSymbols>) -> Result<Built<'t>> {
    let manifest = Manifest::of(tree)?;
    let base = match manifest.names {
        Names::Game => Some(base.ok_or_else(|| anyhow!("{MANIFEST} asks for game names; the game is needed"))?),
        Names::Package => None,
    };

    let mut groups = BTreeMap::new();
    let mut semiglobals = Vec::new();
    for (path, data) in &tree.files {
        if let Some(folder) = path.strip_suffix(GROUP_FILE)
            && (folder.is_empty() || folder.ends_with('/'))
        {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Group {
                group: u32,
                semiglobal: Option<toml::Value>,
            }
            let g: Group = toml::from_str(std::str::from_utf8(data)?).with_context(|| path.clone())?;
            groups.insert(folder.to_owned(), g.group);
            if let Some(v) = g.semiglobal {
                let (instance, glob) = forms::glob::from_value(&v).map_err(|e| anyhow!("{path}: {e}"))?;
                semiglobals.push((path, ResourceKey::new(TypeId::GLOB, g.group, instance, 0), glob));
            }
        }
    }

    let mut source = SourceResources {
        resources: BTreeMap::new(),
        trees: BTreeMap::new(),
    };
    let mut origin: BTreeMap<ResourceKey, &str> = BTreeMap::new();
    for (path, key, glob) in semiglobals {
        origin.insert(key, path);
        source.resources.insert(key, Cow::Owned(glob));
    }
    let mut sasm = Vec::new();
    // Forms that can name trees, built once every tree has its instance.
    let mut naming_trees = Vec::new();
    for (path, data) in &tree.files {
        if path == MANIFEST
            || path.ends_with(meta::SUFFIX)
            || groups.contains_key(path.strip_suffix(GROUP_FILE).unwrap_or("\0"))
        {
            continue;
        }
        let (folder, group) = groups
            .iter()
            .filter(|(f, _)| path.starts_with(f.as_str()))
            .max_by_key(|(f, _)| f.len())
            .ok_or_else(|| anyhow!("{path} is not in a group folder (one with a {GROUP_FILE})"))?;
        let rest = &path[folder.len()..];
        if let Some(file) = rest.strip_prefix("raw/") {
            let key = parse_raw_name(file, *group).ok_or_else(|| anyhow!("{path}: not a TYPE-INSTANCE.bin name"))?;
            claim(&mut origin, key, path)?;
            source.resources.insert(key, Cow::Borrowed(data));
        } else if rest.starts_with("bhav/") && rest.ends_with(".sasm") {
            let text = std::str::from_utf8(data).with_context(|| format!("{path} is not UTF-8"))?;
            let declared = declared_trees(text).map_err(|e| anyhow!("{path}:{e}"))?;
            let mut unnumbered = Vec::new();
            for (instance, name) in declared {
                match instance {
                    Some(instance) => {
                        let key = ResourceKey::new(TypeId::BHAV, *group, instance, 0);
                        claim(&mut origin, key, path)?;
                        source.trees.insert(key, name);
                    }
                    None => {
                        let name = String::from_utf8(name)
                            .ok()
                            .filter(|n| n.bytes().all(|b| (0x20..0x7F).contains(&b)))
                            .ok_or_else(|| {
                                anyhow!("{path}: a tree without an instance needs a printable ASCII name")
                            })?;
                        if unnumbered.contains(&name) {
                            bail!("{path}: two trees without an instance are named {name:?}");
                        }
                        unnumbered.push(name);
                    }
                }
            }
            sasm.push(SasmFile {
                path,
                group: *group,
                text,
                unnumbered,
                allocated: HashMap::new(),
            });
        } else if let Some(file) = rest.strip_prefix("mmat/") {
            let data = if file.ends_with(".toml") {
                read_toml_form(data)
                    .and_then(|(instance, table)| Ok((instance, forms::cpf::from_table(table)?)))
                    .map_err(|e| anyhow!("{path}: {e}"))?
            } else if file.ends_with(".xml") {
                // The XML can't hold the instance, so the file name does.
                let token = file.split([' ', '.']).next().unwrap_or_default();
                let instance = u32::from_str_radix(token, 16)
                    .map_err(|_| anyhow!("{path}: an XML material override's file name starts with its instance"))?;
                (instance, data.clone())
            } else {
                bail!("{path}: mmat/ holds .toml and .xml files");
            };
            let key = ResourceKey::new(TypeId::MMAT, *group, data.0, 0);
            claim(&mut origin, key, path)?;
            source.resources.insert(key, Cow::Owned(data.1));
        } else if let Some((type_id, _)) = TOML_FORMS
            .iter()
            .find(|(_, dir)| rest.strip_prefix(dir).is_some_and(|r| r.starts_with('/')))
            && rest.ends_with(".toml")
        {
            let (instance, table) = read_toml_form(data).map_err(|e| anyhow!("{path}: {e}"))?;
            let key = ResourceKey::new(*type_id, *group, instance, 0);
            if matches!(*type_id, TypeId::TTAB | TypeId::OBJF) {
                claim(&mut origin, key, path)?;
                naming_trees.push((path, key, table));
                continue;
            }
            for (key, data) in toml_resources(key, table).map_err(|e| anyhow!("{path}: {e}"))? {
                claim(&mut origin, key, path)?;
                source.resources.insert(key, Cow::Owned(data));
            }
        } else {
            bail!(
                "{path}: unknown file; group folders hold bhav/*.sasm, bcon/, fwav/, objd/, objf/, slot/, tprp/, ttab/, str/, ttas/ and ctss/*.toml, mmat/*.toml and *.xml, and raw/*.bin"
            );
        }
    }

    let report = allocate(tree, &mut sasm, &mut source, &mut origin, base)?;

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
        named.extend(built.map_err(|e| anyhow!("{path}: {e}"))?);
    }
    drop(names);
    for (key, data) in named {
        source.resources.insert(key, Cow::Owned(data));
    }

    let symbols = PackageSymbols::layered(&source, base);
    let mut resources: BTreeMap<_, _> = source.resources.iter().map(|(&k, d)| (k, d.clone())).collect();
    for f in sasm {
        let assembled = assemble_allocated(
            f.text,
            |name| f.allocated.get(name).copied(),
            |i| symbols.for_tree(f.group, i),
        )
        .map_err(|e| anyhow!("{}:{e}", f.path))?;
        for a in assembled {
            resources.insert(
                ResourceKey::new(TypeId::BHAV, f.group, a.instance, 0),
                Cow::Owned(a.bhav.to_bytes()),
            );
        }
    }
    Ok(Built {
        manifest,
        resources,
        report,
    })
}

/// A TOML form's resources: the one it describes, and a TRCN or NREF folded into it.
fn toml_resources(key: ResourceKey, table: toml::Table) -> Result<Vec<(ResourceKey, Vec<u8>)>> {
    let with = |type_id| ResourceKey { type_id, ..key };
    Ok(match key.type_id {
        TypeId::BCON => {
            let (bcon, trcn) = forms::bcon::from_table(table)?;
            [Some((key, bcon)), trcn.map(|t| (with(TypeId::TRCN), t))]
                .into_iter()
                .flatten()
                .collect()
        }
        TypeId::OBJD => {
            let (objd, nref) = forms::objd::from_table(table)?;
            [Some((key, objd)), nref.map(|n| (with(NREF), n))]
                .into_iter()
                .flatten()
                .collect()
        }
        TypeId::TTAB => vec![(key, forms::ttab::from_table(table)?)],
        TypeId::OBJF => vec![(key, forms::objf::from_table(table)?)],
        TypeId::TPRP => vec![(key, forms::tprp::from_table(table)?)],
        TypeId::SLOT => vec![(key, forms::slot::from_table(table)?)],
        TypeId::FWAV => vec![(key, forms::fwav::from_table(table)?)],
        _ => vec![(key, forms::str::from_table(table)?)],
    })
}

/// Replaces the tree names a TTAB's `action` and `guard` or an OBJf's hooks give with the
/// instances of the trees of that name in the same group.
fn name_trees(table: &mut toml::Table, key: ResourceKey, names: &HashMap<(u32, &[u8]), Option<u32>>) -> Result<()> {
    let resolve = |v: &mut toml::Value| -> Result<()> {
        if let toml::Value::String(name) = v {
            *v = match names.get(&(key.group, name.as_bytes())) {
                Some(Some(instance)) => toml::Value::Integer((*instance).into()),
                Some(None) => bail!("several trees in group {} are named {name:?}", group_token(key.group)),
                None => bail!("no tree in group {} is named {name:?}", group_token(key.group)),
            };
        }
        Ok(())
    };
    let hooks: Vec<&mut toml::Value> = match key.type_id {
        TypeId::TTAB => match table.get_mut("interaction") {
            Some(toml::Value::Array(list)) => list.iter_mut().collect(),
            _ => Vec::new(),
        },
        _ => table
            .iter_mut()
            .filter(|(k, _)| forms::objf::event_number(k).is_some())
            .map(|(_, v)| v)
            .collect(),
    };
    for hook in hooks {
        match hook {
            toml::Value::Table(t) => {
                for k in ["action", "guard"] {
                    if let Some(v) = t.get_mut(k) {
                        resolve(v)?;
                    }
                }
            }
            v => resolve(v)?,
        }
    }
    Ok(())
}

/// Gives every tree without an instance the one its file's sidecar records, or else the lowest
/// free instance of its group's scope, and says which sidecars change.
fn allocate<'t>(
    tree: &'t SourceTree,
    sasm: &mut [SasmFile<'t>],
    source: &mut SourceResources<'t>,
    origin: &mut BTreeMap<ResourceKey, &'t str>,
    base: Option<&PackageSymbols>,
) -> Result<BuildReport> {
    let mut report = BuildReport::default();
    // Instances the sidecars keep are claimed first, so new ones can't take them.
    let mut kept = Vec::new();
    for f in sasm.iter() {
        let sidecar_path = tree
            .files
            .get_key_value(&format!("{}{}", f.path, meta::SUFFIX))
            .map(|(p, _)| p.as_str());
        let sidecar = match sidecar_path {
            Some(p) => meta::Sidecar::parse(&tree.files[p]).with_context(|| p.to_owned())?,
            None => meta::Sidecar::default(),
        };
        let taken = |instance| origin.contains_key(&ResourceKey::new(TypeId::BHAV, f.group, instance, 0));
        let instances = meta::match_trees(&f.unnumbered, &sidecar, taken);
        for (name, instance) in f.unnumbered.iter().zip(&instances) {
            if let (Some(instance), Some(p)) = (instance, sidecar_path) {
                let key = ResourceKey::new(TypeId::BHAV, f.group, *instance, 0);
                claim(origin, key, p)?;
                source.trees.insert(key, name.clone().into_bytes());
            }
        }
        kept.push((sidecar_path, sidecar, instances));
    }

    let objects: HashSet<u32> = origin
        .keys()
        .filter(|k| k.type_id == TypeId::OBJD)
        .map(|k| k.group)
        .collect();
    let semiglobal_groups: HashSet<u32> = source
        .resources
        .iter()
        .filter(|(k, _)| k.type_id == TypeId::GLOB)
        .filter_map(|(_, d)| plumb_resources::Glob::parse(d).ok()?.semiglobal_group())
        .collect();
    let mut used: HashMap<u32, BTreeSet<u32>> = HashMap::new();
    for (f, (sidecar_path, old, instances)) in sasm.iter_mut().zip(kept) {
        if f.unnumbered.is_empty() && sidecar_path.is_none() {
            continue;
        }
        let path = sidecar_path.map_or_else(|| format!("{}{}", f.path, meta::SUFFIX), str::to_owned);
        let mut sidecar = meta::Sidecar::default();
        for (name, instance) in f.unnumbered.iter().zip(instances) {
            let used = used.entry(f.group).or_insert_with(|| {
                let game = base.map(|b| b.group_keys(f.group)).unwrap_or_default();
                origin
                    .keys()
                    .copied()
                    .chain(game)
                    .filter(|k| k.type_id == TypeId::BHAV && k.group == f.group)
                    .map(|k| k.instance)
                    .collect()
            });
            let instance = match instance {
                Some(instance) => instance,
                None => {
                    let scope = if f.group == GLOBAL_GROUP {
                        bail!(
                            "{}: global trees are shared by every object and mod; give {name:?} its instance",
                            f.path
                        );
                    } else if objects.contains(&f.group) {
                        Scope::Private
                    } else if semiglobal_groups.contains(&f.group)
                        || base.is_some_and(|b| b.semiglobal_name(f.group).is_some())
                    {
                        Scope::Semiglobal
                    } else {
                        bail!(
                            "{}: group {} has no object definition and no GLOB names it, so {name:?} could be private or semi-global; give it its instance",
                            f.path,
                            group_token(f.group)
                        );
                    };
                    let range = scope.trees();
                    let instance = meta::lowest_free(range.clone(), used).ok_or_else(|| {
                        anyhow!(
                            "{}: no free {} tree instance in 0x{:04X}–0x{:04X} for {name:?}",
                            f.path,
                            scope.name(),
                            range.start(),
                            range.end()
                        )
                    })?;
                    let key = ResourceKey::new(TypeId::BHAV, f.group, instance, 0);
                    claim(origin, key, f.path)?;
                    source.trees.insert(key, name.clone().into_bytes());
                    report.allocated.push((path.clone(), key, name.clone()));
                    instance
                }
            };
            used.insert(instance);
            f.allocated.insert(name.clone().into_bytes(), instance);
            sidecar.trees.insert(name.clone(), instance);
        }
        let text = (!sidecar.trees.is_empty()).then(|| sidecar.to_toml());
        if sidecar_path.is_some_and(|_| sidecar != old) || (sidecar_path.is_none() && text.is_some()) {
            report.sidecars.push((path, text));
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_names_round_trip() {
        let keys = [
            ResourceKey::new(TypeId::STR, 0xFFFF_FFFF, 0x12E, 0),
            ResourceKey::new(TypeId(0x7B1A_CFCD), 0x7F00_0001, 0xFF00_1234, 0x1C05_0000),
            ResourceKey::new(TypeId::fourcc(b"Li~Z"), 1, 2, 0),
        ];
        for key in keys {
            for hex in [false, true] {
                let name = raw_name(key, hex);
                assert_eq!(parse_raw_name(&name, key.group), Some(key), "{name}");
            }
        }
        assert_eq!(raw_name(keys[0], false), "STR#-0000012E.bin");
        assert_eq!(raw_name(keys[2], false), "4C697E5A-00000002.bin");
        assert_eq!(parse_raw_name("STR#-12E.bin", 0), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(
            slug("Interaction - Gender Pref - Adjust Bi %"),
            "interaction-gender-pref-adjust-bi"
        );
        assert_eq!(slug("  --  "), "");
        assert!(slug(&"word ".repeat(20)).len() <= SLUG_LEN);
    }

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
        let built = build_resources(&t, None).unwrap();
        let key = |i| ResourceKey::new(TypeId::BHAV, LOCAL_GROUP, i, 0);
        assert!(built.resources.contains_key(&key(0x1001)) && built.resources.contains_key(&key(0x1002)));
        let ttab = plumb_resources::Ttab::parse(&built.resources[&ResourceKey::new(TypeId::TTAB, LOCAL_GROUP, 0x81, 0)]);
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
        let again = build_resources(&t, None).unwrap();
        assert!(again.report.allocated.is_empty());
        let (_, text) = &again.report.sidecars[0];
        assert!(
            text.as_ref().unwrap().contains("\"Hello - Guard\" = 0x1002"),
            "renamed: {text:?}"
        );

        // A copy of the file with its sidecar claims the same instances.
        t.files.insert("o/bhav/copy.sasm".into(), NEW_TREES.as_bytes().to_vec());
        t.files.insert("o/bhav/copy.sasm.meta".into(), t.files[path].clone());
        let err = build_resources(&t, None).err().unwrap().to_string();
        assert!(err.contains("are both") && err.contains("delete its entry"), "{err}");
    }

    #[test]
    fn global_trees_need_their_instance() {
        let mut t = tree(&[]);
        t.files.insert(
            format!("g/{GROUP_FILE}"),
            format!("group = 0x{GLOBAL_GROUP:08X}\n").into_bytes(),
        );
        t.files.insert("g/bhav/x.sasm".into(), NEW_TREES.as_bytes().to_vec());
        let err = build_resources(&t, None).err().unwrap().to_string();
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
