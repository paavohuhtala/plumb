//! Inheritance: a group folder whose `group.toml` names a base object in an `[inherit]` table.
//! In a group of its own the folder is a clone: the build copies in every resource of the base's
//! group it has no file for, and the base's colour options re-keyed to the clone's GUIDs. In the
//! base's own group it is an override and builds only its files. [`fork`] writes an inherited
//! resource into the folder as a file. Specified in `docs/formats/source-tree.md#inheritance`;
//! the design is `docs/object-cloning.md`.
//!
//! ```toml
//! group = 0xFFFFFFFF  # the package's own group
//! semiglobal = "TelevisionGlobals"
//!
//! [inherit]
//! object = 0x3738A2E9  # Trottco 27" MultiVid IV
//! recolors = "all"
//! ```

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context as _, Result, anyhow, bail};
use plumb_core::dbpf::IndexFormat;
use plumb_core::{ResourceKey, TypeId};
use plumb_resources::bin::{FILENAME_LEN, filename_text};
use plumb_resources::objd::field;
use plumb_resources::{Cpf, Objd, StrTable};
use simantics_asm::forms;
use toml::Spanned;

use crate::NREF;
use crate::build::{build_resources_inheriting, file_resources, read_group_file};
use crate::diag::Diagnostic;
use crate::edit::set_field;
use crate::naming::{group_toml, instance_token, slug};
use crate::sima::{Map, Sima};
use crate::symbols::{PackageSymbols, Resources};
use crate::tree::{GROUP_FILE, LOCAL_GROUP, MANIFEST, Manifest, Names, SourceTree};
use crate::unpack::{Form, Layout, english_only};

/// Which of the base's colour options a clone gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Recolors {
    /// Every one.
    #[default]
    All,
    /// Those marked `defaultMaterial`.
    Default,
    None,
}

impl Recolors {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Default => "default",
            Self::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::All, Self::Default, Self::None]
            .into_iter()
            .find(|r| r.name() == s)
    }
}

/// A folder's `[inherit]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inherit {
    /// The base's lead GUID.
    pub object: u32,
    pub recolors: Recolors,
    /// Resources of the base left out, by type and instance.
    pub exclude: Vec<(TypeId, u32)>,
}

impl Inherit {
    pub fn new(object: u32) -> Self {
        Self {
            object,
            recolors: Recolors::All,
            exclude: Vec::new(),
        }
    }

    /// The table as `group.toml` writes it, after the group's own keys; `name` is the base's,
    /// for a comment.
    pub fn to_toml(&self, name: Option<&str>) -> String {
        let comment = name.map(|n| format!("  # {n}")).unwrap_or_default();
        let mut text = format!(
            "\n[inherit]\nobject = 0x{:08X}{comment}\nrecolors = \"{}\"\n",
            self.object,
            self.recolors.name()
        );
        if !self.exclude.is_empty() {
            let list: Vec<String> = self
                .exclude
                .iter()
                .map(|&(t, i)| format!("\"{}\"", resource_token(t, i)))
                .collect();
            text.push_str(&format!("exclude = [{}]\n", list.join(", ")));
        }
        text
    }
}

/// `[inherit]` as `group.toml` holds it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawInherit {
    object: u32,
    recolors: Option<Spanned<String>>,
    exclude: Option<Vec<Spanned<String>>>,
}

impl RawInherit {
    pub(crate) fn read(self, path: &str, text: &str) -> Result<Inherit, Diagnostic> {
        let recolors = match &self.recolors {
            None => Recolors::All,
            Some(v) => Recolors::parse(v.get_ref()).ok_or_else(|| {
                let message = format!("recolors is \"all\", \"default\" or \"none\", not {:?}", v.get_ref());
                Diagnostic::in_toml(path, text, v.span(), message)
            })?,
        };
        let mut exclude = Vec::new();
        for v in self.exclude.iter().flatten() {
            let resource = parse_resource(v.get_ref()).ok_or_else(|| {
                let message = format!("{:?} is not TYPE/INSTANCE, such as \"OBJD/41AB\"", v.get_ref());
                Diagnostic::in_toml(path, text, v.span(), message)
            })?;
            exclude.push(resource);
        }
        Ok(Inherit {
            object: self.object,
            recolors,
            exclude,
        })
    }
}

/// Types a source tree's coding resources have, matched by name without regard to case.
const NAMED_TYPES: [TypeId; 15] = [
    TypeId::BHAV,
    TypeId::BCON,
    TypeId::CTSS,
    TypeId::FWAV,
    TypeId::GLOB,
    TypeId::OBJD,
    TypeId::OBJF,
    TypeId::SLOT,
    TypeId::STR,
    TypeId::TPRP,
    TypeId::TRCN,
    TypeId::TTAB,
    TypeId::TTAS,
    NREF,
    TypeId::MMAT,
];

/// `TYPE/INSTANCE` (`TTAB/81`, `objf/41a7`, `4C697E5A/2E1A4DE8`), the instance in hex.
pub fn parse_resource(s: &str) -> Option<(TypeId, u32)> {
    let (type_name, instance) = s.split_once('/')?;
    let type_id = NAMED_TYPES
        .into_iter()
        .find(|t| t.name().eq_ignore_ascii_case(type_name))
        .or_else(|| TypeId::from_name(type_name))?;
    let instance = u32::from_str_radix(instance.trim_start_matches("0x"), 16).ok()?;
    Some((type_id, instance))
}

/// A resource as [`parse_resource`] reads it.
pub fn resource_token(type_id: TypeId, instance: u32) -> String {
    format!("{}/{}", type_id.name(), instance_token(instance))
}

/// The colour options of the effective view: material overrides (MMAT) by the GUID they name.
#[derive(Debug, Default)]
pub struct ColourOptions {
    by_key: BTreeMap<ResourceKey, (u32, Vec<u8>)>,
    by_guid: HashMap<u32, BTreeSet<ResourceKey>>,
}

impl ColourOptions {
    /// Adds every MMAT of `resources`; a key added before is replaced, as a later package's copy
    /// replaces an earlier one's. Returns how many were added.
    pub fn add(&mut self, resources: &dyn Resources) -> usize {
        let mut n = 0;
        for key in resources.keys().into_iter().filter(|k| k.type_id == TypeId::MMAT) {
            if let Some(data) = resources.get(&key) {
                n += usize::from(self.insert(key, data.into_owned()));
            }
        }
        n
    }

    /// Adds one MMAT, if it names an object.
    pub fn insert(&mut self, key: ResourceKey, data: Vec<u8>) -> bool {
        let Some(guid) = Cpf::parse(&data).ok().and_then(|c| c.get_u32("objectGUID")) else {
            return false;
        };
        if let Some((old, _)) = self.by_key.insert(key, (guid, data))
            && let Some(keys) = self.by_guid.get_mut(&old)
        {
            keys.remove(&key);
        }
        self.by_guid.entry(guid).or_default().insert(key);
        true
    }

    /// The colour options naming `guid`, in key order.
    pub fn of(&self, guid: u32) -> impl Iterator<Item = (ResourceKey, &[u8])> {
        self.by_guid
            .get(&guid)
            .into_iter()
            .flatten()
            .map(|k| (*k, self.by_key[k].1.as_slice()))
    }

    /// The colour option under `key`.
    pub fn get(&self, key: &ResourceKey) -> Option<&[u8]> {
        self.by_key.get(key).map(|(_, d)| d.as_slice())
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

/// One tile of a base object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub instance: u32,
    pub guid: u32,
    pub filename: String,
    /// Its catalog strings' CTSS instance.
    pub catalog_strings: u32,
}

/// The group of the object whose lead GUID is `guid` in `game`, and its tiles: the lead first,
/// then the OBJDs of the group sharing its multi-tile master ID, by instance.
pub fn base_object(game: &PackageSymbols, guid: u32) -> Option<(u32, Vec<Tile>)> {
    let lead = game.object_key(guid)?;
    let mut objds: Vec<(ResourceKey, Objd)> = game
        .group_keys(lead.group)
        .into_iter()
        .filter(|k| k.type_id == TypeId::OBJD)
        .filter_map(|k| Some((k, Objd::parse(&game.get(&k)?).ok()?)))
        .collect();
    objds.sort_by_key(|(k, _)| (*k != lead, *k));
    let master = objds.first().filter(|(k, _)| *k == lead)?.1.fields[field::MULTI_TILE_MASTER_ID];
    let tiles = objds
        .iter()
        .filter(|(k, o)| *k == lead || (master != 0 && o.fields[field::MULTI_TILE_MASTER_ID] == master))
        .map(|(k, o)| Tile {
            instance: k.instance,
            guid: o.guid(),
            filename: filename_text(&o.filename),
            catalog_strings: u32::from(o.fields[field::CATALOG_STRINGS_ID]),
        })
        .collect();
    Some((lead.group, tiles))
}

/// The filename each tile of a clone named `name` gets: the lead takes the name, a tile named
/// after the lead keeps what follows the lead's name, and the others keep theirs.
pub fn tile_names(name: &str, tiles: &[Tile]) -> Vec<String> {
    let lead = tiles.first().map_or("", |t| t.filename.as_str());
    tiles
        .iter()
        .enumerate()
        .map(|(i, t)| match t.filename.strip_prefix(lead) {
            _ if i == 0 => name.to_owned(),
            Some(rest) => format!("{name}{rest}"),
            None => t.filename.clone(),
        })
        .collect()
}

/// What a folder inherits.
#[derive(Debug)]
pub struct Inheritance {
    /// The folder's group.
    pub group: u32,
    pub base_group: u32,
    pub tiles: Vec<Tile>,
    /// Every resource the folder inherits, under its own group: the base group's, then the
    /// re-keyed colour options.
    pub resources: BTreeMap<ResourceKey, Vec<u8>>,
    /// The re-keyed colour options, with the key each comes from.
    pub recolored: BTreeMap<ResourceKey, ResourceKey>,
    /// The folder is the base's own group: an override, which keeps the base's identity and
    /// inherits from the game in place.
    pub is_override: bool,
}

/// What the folder of `group` with `inherit` inherits from `game` and `colours`.
/// `clone_guid` gives the clone's GUID for a base tile's instance, once the clone has that
/// tile's OBJD; colour options of a tile without one are left out.
pub fn inheritance(
    game: &PackageSymbols,
    colours: Option<&ColourOptions>,
    group: u32,
    inherit: &Inherit,
    clone_guid: &dyn Fn(u32) -> Option<u32>,
) -> Result<Inheritance, String> {
    let (base_group, tiles) = base_object(game, inherit.object)
        .ok_or_else(|| format!("no object in the game has the GUID 0x{:08X}", inherit.object))?;
    let is_override = group == base_group;
    let excluded = |type_id, instance| inherit.exclude.contains(&(type_id, instance));
    let tile_guids: HashSet<u32> = tiles.iter().map(|t| t.guid).collect();
    let mut base_keys = game.group_keys(base_group);
    base_keys.sort();
    // Other objects in the group keep their definitions, function tables and names to themselves.
    let mut others = HashSet::new();
    if !is_override {
        for k in base_keys.iter().filter(|k| k.type_id == TypeId::OBJD) {
            if !tiles.iter().any(|t| t.instance == k.instance) {
                others.insert(k.instance);
            }
        }
    }
    let mut resources = BTreeMap::new();
    for key in base_keys {
        let own = matches!(key.type_id, TypeId::OBJD | TypeId::OBJF) || key.type_id == NREF;
        if key.type_id == TypeId::DIR || (own && others.contains(&key.instance)) {
            continue;
        }
        if !is_override && excluded(key.type_id, key.instance) {
            continue;
        }
        let data = game
            .get(&key)
            .ok_or_else(|| format!("{key} of the base can't be read"))?;
        // Colour options in the group naming the base are re-keyed with the rest.
        let names_base = key.type_id == TypeId::MMAT
            && Cpf::parse(&data)
                .ok()
                .and_then(|c| c.get_u32("objectGUID"))
                .is_some_and(|g| tile_guids.contains(&g));
        if names_base && !is_override {
            continue;
        }
        resources.insert(ResourceKey { group, ..key }, data.into_owned());
    }

    let mut recolored = BTreeMap::new();
    if let (Some(colours), false, false) = (colours, is_override, inherit.recolors == Recolors::None) {
        let mut found: Vec<(ResourceKey, &[u8], u32)> = Vec::new();
        for tile in &tiles {
            if let Some(new) = clone_guid(tile.instance) {
                found.extend(colours.of(tile.guid).map(|(k, d)| (k, d, new)));
            }
        }
        found.sort_by_key(|(k, _, _)| *k);
        let mut used: BTreeSet<ResourceKey> = resources.keys().copied().collect();
        for (key, data, new) in found {
            if excluded(TypeId::MMAT, key.instance) {
                continue;
            }
            let Some(bytes) = rekey(data, new, inherit.recolors) else {
                continue;
            };
            let mut at = ResourceKey::new(TypeId::MMAT, group, key.instance, key.resource);
            while !used.insert(at) {
                at.instance = at.instance.wrapping_add(1);
            }
            resources.insert(at, bytes);
            recolored.insert(at, key);
        }
    }
    Ok(Inheritance {
        group,
        base_group,
        tiles,
        resources,
        recolored,
        is_override,
    })
}

/// A colour option re-keyed to the object `guid`: its `objectGUID`, and a `family` derived from
/// the GUID and the old family, so rebuilding gives the same one. `None` if `recolors` leaves it
/// out.
fn rekey(data: &[u8], guid: u32, recolors: Recolors) -> Option<Vec<u8>> {
    let mut cpf = Cpf::parse(data).ok()?;
    if recolors == Recolors::Default && cpf.get_bool("defaultMaterial") != Some(true) {
        return None;
    }
    cpf.set_u32("objectGUID", guid);
    if let Some(family) = cpf.get_text("family") {
        cpf.set_text("family", &derived_family(guid, &family));
    }
    Some(cpf.to_bytes())
}

/// A UUID (version 4 layout) from a clone's GUID and a base swatch's family.
pub fn derived_family(guid: u32, family: &str) -> String {
    let hash = xxhash_rust::xxh3::xxh3_128(format!("{guid:08x}\0{}", family.to_lowercase()).as_bytes());
    let mut b = hash.to_be_bytes();
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// OBJD fields that hold an object's GUID; a fork points the ones naming the base's own tiles
/// at the clone's.
const GUID_FIELDS: [usize; 5] = [
    field::GUID,
    0x15, // diagonal selector
    0x17, // grid-aligned selector
    field::PROXY_GUID,
    0x34, // job object
];

/// A clone's identity, which its OBJD and catalog string forks take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    /// The catalog description, if it changes.
    pub description: Option<String>,
    /// Base tile GUID → the clone's.
    pub guids: BTreeMap<u32, u32>,
}

/// A base tile's OBJD as the clone's: its GUID fields that name the base's tiles name the
/// clone's, the filename (and the stored name when it repeats it) is `tile_name`, and a zero
/// `original_guid` becomes the base tile's GUID.
pub fn fork_objd(data: &[u8], tile_name: &str, guids: &BTreeMap<u32, u32>) -> Result<Vec<u8>> {
    if tile_name.is_empty() || tile_name.len() >= FILENAME_LEN {
        bail!("{tile_name:?} isn't 1 to {} bytes", FILENAME_LEN - 1);
    }
    let mut objd = Objd::parse(data)?;
    let old_guid = objd.guid();
    for f in GUID_FIELDS {
        if let Some(&new) = guids.get(&objd.field_u32(f)) {
            objd.fields[f] = new as u16;
            objd.fields[f + 1] = (new >> 16) as u16;
        }
    }
    if objd.field_u32(field::ORIGINAL_GUID) == 0 {
        objd.fields[field::ORIGINAL_GUID] = old_guid as u16;
        objd.fields[field::ORIGINAL_GUID + 1] = (old_guid >> 16) as u16;
    }
    let stored_matches = objd.name.as_deref() == Some(filename_text(&objd.filename).as_bytes());
    objd.filename = [0; FILENAME_LEN];
    objd.filename[..tile_name.len()].copy_from_slice(tile_name.as_bytes());
    if stored_matches {
        objd.name = Some(tile_name.as_bytes().to_vec());
    }
    Ok(objd.to_bytes())
}

/// A clone's name reference (NREF): its name in Maxis' underscore style.
pub fn name_reference(name: &str) -> Vec<u8> {
    name.replace(' ', "_").into_bytes()
}

/// Catalog strings with `name` as string 0 and, if given, `description` as string 1, in every
/// language.
pub fn fork_catalog(data: &[u8], name: &str, description: Option<&str>) -> Result<Vec<u8>> {
    let mut table = StrTable::parse(data)?;
    let mut index = BTreeMap::<u8, usize>::new();
    for e in &mut table.entries {
        let i = index.entry(e.language).or_default();
        match (*i, description) {
            (0, _) => e.value = name.as_bytes().to_vec(),
            (1, Some(d)) => e.value = d.as_bytes().to_vec(),
            _ => {}
        }
        *i += 1;
    }
    Ok(table.to_bytes())
}

/// Files [`fork`] writes into a folder, and the resources they hold.
#[derive(Debug, Default)]
pub struct Forked {
    /// Path in the tree → contents; `group.toml` when a GLOB is forked into its `semiglobal`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Every resource the files hold, the asked-for ones and those folded in with them.
    pub keys: Vec<ResourceKey>,
}

/// Forks `keys`, inherited resources of the folder `folder` (with its `/`) of `tree`, into files
/// of the folder. A clone's OBJDs, name references and catalog strings take `identity`; other
/// forks are the inherited resource verbatim. `from` gives contents to fork from in place of the
/// inherited ones, `current` the folder group's resources its files build, which give the forks'
/// names. A key the folder's files already build can't be forked.
#[allow(clippy::too_many_arguments)]
pub fn fork(
    tree: &SourceTree,
    folder: &str,
    inheritance: &Inheritance,
    keys: &[ResourceKey],
    identity: Option<&Identity>,
    from: Option<&BTreeMap<ResourceKey, Vec<u8>>>,
    current: &BTreeMap<ResourceKey, Vec<u8>>,
    game: &PackageSymbols,
) -> Result<Forked> {
    let group = inheritance.group;
    let mut forked: BTreeMap<ResourceKey, Vec<u8>> = inheritance.resources.clone();
    if let Some(from) = from {
        for (k, d) in from {
            if forked.contains_key(k) {
                forked.insert(*k, d.clone());
            }
        }
    }
    if let (Some(identity), false) = (identity, inheritance.is_override) {
        apply_identity(&mut forked, inheritance, identity)?;
    }
    for key in keys {
        if !forked.contains_key(key) {
            bail!("{} isn't inherited", resource_token(key.type_id, key.instance));
        }
        if current.contains_key(key) {
            bail!("{} is forked already", resource_token(key.type_id, key.instance));
        }
    }
    let wanted: BTreeSet<ResourceKey> = keys.iter().copied().collect();
    let mut all: BTreeMap<ResourceKey, Cow<[u8]>> = forked.iter().map(|(k, d)| (*k, Cow::Borrowed(&d[..]))).collect();
    for (k, d) in current {
        if !wanted.contains(k) {
            all.insert(*k, Cow::Borrowed(&d[..]));
        }
    }
    let map = Map(&all);
    let symbols = PackageSymbols::layered(&map, Some(game));
    let layout = Layout::new(&map, &symbols, Some(&[group]));
    let layout_folder = layout.folder(group).context("the folder has no resources")?.to_owned();
    let group_path = format!("{folder}{GROUP_FILE}");
    let mut out = Forked::default();
    let mut held = BTreeSet::new();
    for &key in keys {
        if held.contains(&key) {
            continue;
        }
        let file = layout
            .resource_file(&map, &symbols, key)
            .ok_or_else(|| anyhow!("{key} can't be read"))?;
        if let Some(k) = file.holds.iter().find(|k| current.contains_key(k)) {
            bail!(
                "{} is written with {}, which is forked already",
                resource_token(key.type_id, key.instance),
                resource_token(k.type_id, k.instance)
            );
        }
        held.extend(file.holds.iter().copied());
        out.keys.extend(file.holds.iter().copied());
        if file.form == Form::Group {
            let text = std::str::from_utf8(&file.data)?;
            let value = text
                .lines()
                .find_map(|l| l.strip_prefix("semiglobal = "))
                .context("no semiglobal")?;
            let old = out
                .files
                .get(&group_path)
                .or_else(|| tree.files.get(&group_path))
                .context("the folder has no group.toml")?;
            let old = std::str::from_utf8(old)?;
            let edit = set_field(&group_path, old, "semiglobal", Some(value)).map_err(|d| anyhow!("{d}"))?;
            out.files.insert(group_path.clone(), edit.apply(old).into_bytes());
            continue;
        }
        let rest = file
            .path
            .strip_prefix(&format!("{layout_folder}/"))
            .context("a file outside its folder")?;
        let path = format!("{folder}{rest}");
        if tree.files.contains_key(&path) {
            bail!("{path} exists already");
        }
        out.files.insert(path, file.data);
    }
    Ok(out)
}

/// Gives the inherited tile OBJDs, their name references and their catalog strings the clone's
/// identity.
fn apply_identity(
    resources: &mut BTreeMap<ResourceKey, Vec<u8>>,
    inheritance: &Inheritance,
    identity: &Identity,
) -> Result<()> {
    let group = inheritance.group;
    let names = tile_names(&identity.name, &inheritance.tiles);
    for (tile, tile_name) in inheritance.tiles.iter().zip(&names) {
        let key = ResourceKey::new(TypeId::OBJD, group, tile.instance, 0);
        if let Some(data) = resources.get(&key)
            && identity.guids.contains_key(&tile.guid)
        {
            let objd = fork_objd(data, tile_name, &identity.guids)?;
            resources.insert(key, objd);
            let nref = ResourceKey { type_id: NREF, ..key };
            if resources.contains_key(&nref) {
                resources.insert(nref, name_reference(&identity.name));
            }
        }
        let ctss = ResourceKey::new(TypeId::CTSS, group, tile.catalog_strings, 0);
        if let Some(data) = resources.get(&ctss) {
            let table = fork_catalog(data, &identity.name, identity.description.as_deref())?;
            resources.insert(ctss, table);
        }
    }
    Ok(())
}

/// The keys a clone forks at creation: its tiles' OBJDs and catalog strings, and the GLOB when
/// `group.toml` can say it.
fn identity_keys(inheritance: &Inheritance) -> Vec<ResourceKey> {
    let group = inheritance.group;
    let mut keys = BTreeSet::new();
    for tile in &inheritance.tiles {
        keys.insert(ResourceKey::new(TypeId::OBJD, group, tile.instance, 0));
        keys.insert(ResourceKey::new(TypeId::CTSS, group, tile.catalog_strings, 0));
    }
    let mut globs = inheritance.resources.iter().filter(|(k, _)| k.type_id == TypeId::GLOB);
    if let (Some((k, d)), None) = (globs.next(), globs.next())
        && k.resource == 0
        && forms::glob::to_value(k.instance, d).is_some()
    {
        keys.insert(*k);
    }
    keys.into_iter()
        .filter(|k| inheritance.resources.contains_key(k))
        .collect()
}

/// A new clone.
pub struct CloneSpec<'a> {
    /// The base's lead GUID.
    pub base: u32,
    pub name: &'a str,
    pub description: Option<&'a str>,
    /// The clone's GUID for each base tile, in [`base_object`]'s order.
    pub guids: &'a [u32],
    pub recolors: Recolors,
    /// Fork everything at creation.
    pub deep: bool,
    /// Contents to fork from in place of the game's, by key in the base's group; each key whose
    /// contents differ from the game's is forked.
    pub from: Option<&'a BTreeMap<ResourceKey, Vec<u8>>>,
    /// The index format of the package; long when a colour option needs it.
    pub index: IndexFormat,
}

/// A clone as a source tree.
#[derive(Debug)]
pub struct Cloned {
    pub tree: SourceTree,
    /// Its group folder, with a trailing `/`.
    pub folder: String,
    pub inheritance: Inheritance,
    pub identity: Identity,
    /// The resources forked into files.
    pub forked: Vec<ResourceKey>,
}

/// The source tree of a clone of the game object `spec.base`: a group folder in the package's own
/// group inheriting from it, with its identity forked, or everything forked when `spec.deep`.
pub fn clone_object(game: &PackageSymbols, colours: Option<&ColourOptions>, spec: &CloneSpec) -> Result<Cloned> {
    let (base_group, tiles) = base_object(game, spec.base)
        .ok_or_else(|| anyhow!("no object in the game has the GUID 0x{:08X}", spec.base))?;
    if spec.guids.len() != tiles.len() {
        bail!("the base has {} tiles; {} GUIDs given", tiles.len(), spec.guids.len());
    }
    let names = tile_names(spec.name, &tiles);
    if let Some(n) = names.iter().find(|n| n.is_empty() || n.len() >= FILENAME_LEN) {
        bail!("the tile name {n:?} isn't 1 to {} bytes", FILENAME_LEN - 1);
    }
    let identity = Identity {
        name: spec.name.to_owned(),
        description: spec.description.map(str::to_owned),
        guids: tiles.iter().map(|t| t.guid).zip(spec.guids.iter().copied()).collect(),
    };
    let by_instance: HashMap<u32, u32> = tiles
        .iter()
        .map(|t| t.instance)
        .zip(spec.guids.iter().copied())
        .collect();
    let inherit = Inherit {
        recolors: spec.recolors,
        ..Inherit::new(spec.base)
    };
    let inheritance =
        inheritance(game, colours, LOCAL_GROUP, &inherit, &|i| by_instance.get(&i).copied()).map_err(|e| anyhow!(e))?;
    let from: Option<BTreeMap<ResourceKey, Vec<u8>>> = spec.from.map(|f| {
        f.iter()
            .filter(|(k, _)| k.group == base_group)
            .map(|(k, d)| {
                (
                    ResourceKey {
                        group: LOCAL_GROUP,
                        ..*k
                    },
                    d.clone(),
                )
            })
            .collect()
    });

    let mut keys: BTreeSet<ResourceKey> = identity_keys(&inheritance).into_iter().collect();
    if spec.deep {
        keys.extend(inheritance.resources.keys().copied());
    } else if let Some(from) = &from {
        for (k, d) in from {
            if let Some(base) = inheritance.resources.get(k) {
                let base = english_only(k, base, true).unwrap_or_else(|| base.clone());
                if *base != **d {
                    keys.insert(*k);
                }
            }
        }
    }

    let folder = match slug(spec.name) {
        s if s.is_empty() => "objects/clone/".to_owned(),
        s => format!("objects/{s}/"),
    };
    let long = inheritance.recolored.keys().any(|k| k.resource != 0);
    let manifest = Manifest {
        index: if long { IndexFormat::Long } else { spec.index },
        names: Names::Game,
        omit_unchanged: false,
    };
    let mut tree = SourceTree::default();
    tree.files.insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    let mut group_text = group_toml(LOCAL_GROUP, None, None);
    group_text.push_str(&inherit.to_toml(Some(&tiles[0].filename)));
    tree.files
        .insert(format!("{folder}{GROUP_FILE}"), group_text.into_bytes());

    let keys: Vec<ResourceKey> = keys.into_iter().collect();
    let forked = fork(
        &tree,
        &folder,
        &inheritance,
        &keys,
        Some(&identity),
        from.as_ref(),
        &BTreeMap::new(),
        game,
    )?;
    tree.files.extend(forked.files);
    Ok(Cloned {
        tree,
        folder,
        inheritance,
        identity,
        forked: forked.keys,
    })
}

/// The identity a clone folder's files give: the name of its lead tile's OBJD and the GUID of
/// every tile it has an OBJD for. `None` until the lead's OBJD is forked.
pub fn identity_of(inheritance: &Inheritance, current: &BTreeMap<ResourceKey, Vec<u8>>) -> Option<Identity> {
    let mut guids = BTreeMap::new();
    let mut name = None;
    for (i, tile) in inheritance.tiles.iter().enumerate() {
        let key = ResourceKey::new(TypeId::OBJD, inheritance.group, tile.instance, 0);
        let Some(objd) = current.get(&key).and_then(|d| Objd::parse(d).ok()) else {
            continue;
        };
        guids.insert(tile.guid, objd.guid());
        if i == 0 {
            name = Some(filename_text(&objd.filename));
        }
    }
    Some(Identity {
        name: name?,
        description: None,
        guids,
    })
}

/// A folder of a tree that inherits, as forking and reverting see it.
#[derive(Debug)]
pub struct Folder {
    /// Its path in the tree, with a trailing `/`.
    pub path: String,
    pub inherit: Inherit,
    pub inheritance: Inheritance,
    /// The resources of the folder's group its files build.
    pub current: BTreeMap<ResourceKey, Vec<u8>>,
    /// The file each of those comes from.
    pub files: BTreeMap<ResourceKey, String>,
    /// Whether the tree builds; when it doesn't, `current` lacks the trees and the interaction
    /// and function tables.
    pub builds: bool,
}

/// The folder `path` of `tree`, which must inherit.
pub fn open_folder(
    tree: &SourceTree,
    path: &str,
    game: &PackageSymbols,
    colours: Option<&ColourOptions>,
    sima: Option<&dyn Sima>,
) -> Result<Folder> {
    let path = match path.trim_end_matches('/') {
        "" => String::new(),
        p => format!("{p}/"),
    };
    let group_path = format!("{path}{GROUP_FILE}");
    let data = tree
        .files
        .get(&group_path)
        .ok_or_else(|| anyhow!("{group_path} doesn't exist"))?;
    let (group, inherit) = read_group_file(&group_path, data)?;
    let inherit = inherit.ok_or_else(|| anyhow!("{group_path} has no [inherit] table"))?;
    let (claimed, gathered) = file_resources(tree, sima)?;
    let mut files: BTreeMap<ResourceKey, String> = claimed
        .iter()
        .filter(|(k, _)| k.group == group)
        .map(|(k, p)| (*k, p.strip_suffix(crate::meta::SUFFIX).unwrap_or(p).to_owned()))
        .collect();
    let (current, builds): (BTreeMap<ResourceKey, Vec<u8>>, bool) =
        match build_resources_inheriting(tree, Some(game), sima, colours) {
            Ok(built) => {
                for (k, p) in &built.origin {
                    if k.group == group && *p != group_path {
                        files.entry(*k).or_insert_with(|| (*p).to_owned());
                    }
                }
                let current = built
                    .resources
                    .iter()
                    .filter(|(k, _)| files.contains_key(k))
                    .map(|(k, d)| (*k, d.to_vec()))
                    .collect();
                (current, true)
            }
            Err(_) => {
                let current = gathered.into_iter().filter(|(k, _)| files.contains_key(k)).collect();
                (current, false)
            }
        };
    let objd_guid = |instance| {
        let data = current.get(&ResourceKey::new(TypeId::OBJD, group, instance, 0))?;
        Some(Objd::parse(data).ok()?.guid())
    };
    let inheritance =
        inheritance(game, colours, group, &inherit, &objd_guid).map_err(|e| anyhow!("{group_path}: {e}"))?;
    Ok(Folder {
        path,
        inherit,
        inheritance,
        current,
        files,
        builds,
    })
}

impl Folder {
    /// The keys `token` names in the folder: `TYPE/INSTANCE`, or a tree's name.
    pub fn resolve(&self, token: &str) -> Result<Vec<ResourceKey>> {
        let known = self
            .inheritance
            .resources
            .keys()
            .chain(self.current.keys())
            .chain(self.files.keys());
        let keys: BTreeSet<ResourceKey> = match parse_resource(token) {
            Some((type_id, instance)) => known
                .filter(|k| k.type_id == type_id && k.instance == instance)
                .copied()
                .collect(),
            None => known
                .filter(|k| k.type_id == TypeId::BHAV)
                .filter(|k| {
                    let data = self.current.get(k).or_else(|| self.inheritance.resources.get(k));
                    data.and_then(|d| crate::tree_name(d.get(..64)?)).as_deref() == Some(token)
                })
                .copied()
                .collect(),
        };
        if keys.is_empty() {
            bail!("nothing in {} is {token:?}", self.path);
        }
        Ok(keys.into_iter().collect())
    }

    /// The inherited resources no file replaces yet.
    pub fn unforked(&self) -> Vec<ResourceKey> {
        self.inheritance
            .resources
            .keys()
            .filter(|k| !self.files.contains_key(k))
            .copied()
            .collect()
    }
}

#[cfg(test)]
mod tests;
