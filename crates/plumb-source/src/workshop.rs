//! The workshop: game objects found by name, extracted as source trees that override them,
//! cloned into new objects that inherit from them, and the inherited parts of a clone or
//! override forked into files and reverted. Every function here computes; the caller writes
//! the files it returns. Formats: `docs/formats/source-tree.md#extract-and-clone`; design:
//! `docs/object-cloning.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use plumb_core::install::{find_uc_packs, packages_in_scan_order};
use plumb_core::{Package, ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::objd::{field, is_secondary_tile};
use plumb_resources::{Objd, StrTable};

use crate::build::{BuildOptions, BuildReport, build, file_resources, read_group_file};
use crate::diag::{Diagnostic, Diagnostics};
use crate::edit::set_field;
use crate::inherit::{self, CloneSpec, Cloned, ColourOptions, Folder, Forked, Identity, Recolors, Tile};
use crate::meta::SUFFIX;
use crate::sima::Sima;
use crate::symbols::{PackageSymbols, Resources};
use crate::tree::{GROUP_FILE, MANIFEST, Manifest, Names, SourceTree};
use crate::unpack::{UnpackOptions, unpack};

/// Why the workshop refuses a request.
#[derive(Debug)]
pub enum Error {
    /// No object's name matches the query, in the group if one was given.
    NoMatch { query: String, group: Option<u32> },
    /// Several objects match the query, listed in GUID or group order.
    Ambiguous { query: String, matches: Vec<GameObject> },
    /// The GUID is no game object's.
    NotAGameObject(u32),
    /// A source tree given as a base holds objects in other than one group.
    ObjectGroups(usize),
    /// A source tree given as a base has no lead tile OBJD.
    NoLead,
    /// The GUID asked for is in use.
    GuidTaken(u32),
    /// A clone's OBJD or catalog strings are to be forked, but its lead's OBJD, which holds its
    /// name, isn't forked.
    Unnamed { lead: u32 },
    /// A path of the tree is in no group folder.
    NotInGroupFolder(String),
    /// A part named for reverting has no file.
    NotForked(String),
    /// A file to revert builds nothing of its folder.
    BuildsNothing(String),
    /// A file to revert builds a part that isn't inherited.
    NotInherited { file: String, part: String },
    /// A file to revert builds a clone tile's OBJD, which carries the clone's GUID.
    CarriesGuid(String),
    /// A file to revert in an override builds a resource the game doesn't have.
    NotAnOverride { file: String, key: ResourceKey },
    /// Nothing in the folder is the part named.
    NoPart { folder: String, part: String },
    /// A part of an override is named other than as `TYPE/INSTANCE`.
    NotAPart(String),
    /// The game has no such resource to fork.
    NotInTheGame(ResourceKey),
    /// A folder of the tree holds the game's group without inheriting from it.
    NotInheriting { group: u32, folder: String },
    /// The tree has problems: files that don't parse or don't build.
    Tree(Diagnostics),
    /// Reading, unpacking or forking failed.
    Source(anyhow::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoMatch { query, group: None } => write!(f, "no object matches {query:?}"),
            Error::NoMatch { query, group: Some(g) } => {
                write!(f, "no object in group 0x{g:08X} matches {query:?}")
            }
            Error::Ambiguous { query, matches } => write!(f, "{} objects match {query:?}", matches.len()),
            Error::NotAGameObject(guid) => write!(f, "0x{guid:08X} is not a game object"),
            Error::ObjectGroups(n) => write!(f, "the tree has {n} object groups; clone one at a time"),
            Error::NoLead => write!(f, "no lead OBJD"),
            Error::GuidTaken(guid) => write!(f, "GUID 0x{guid:08X} is taken"),
            Error::Unnamed { lead } => write!(
                f,
                "the lead's OBJD (0x{lead:04X}) isn't forked, so the clone has no name"
            ),
            Error::NotInGroupFolder(path) => write!(f, "{path} is not in a group folder"),
            Error::NotForked(part) => write!(f, "{part} isn't forked"),
            Error::BuildsNothing(file) => write!(f, "{file} builds nothing of its folder"),
            Error::NotInherited { file, part } => write!(
                f,
                "{file} builds {part}, which isn't inherited; delete the file to remove it"
            ),
            Error::CarriesGuid(part) => write!(f, "{part} carries the clone's GUID and can't be inherited"),
            Error::NotAnOverride { file, key } => write!(
                f,
                "the game has no {key}, so {file} is not an override; delete it to remove it"
            ),
            Error::NoPart { folder, part } => write!(f, "nothing in {folder} is {part}"),
            Error::NotAPart(part) => write!(f, "{part:?} is not TYPE/INSTANCE"),
            Error::NotInTheGame(key) => write!(f, "the game has no {key}"),
            Error::NotInheriting { group, folder } => write!(
                f,
                "{folder} holds the game's group 0x{group:08X} without inheriting from it; fork inside it, or add an [inherit] table"
            ),
            Error::Tree(d) => write!(f, "{d}"),
            Error::Source(e) => write!(f, "{e:#}"),
        }
    }
}

/// The message of a wrapped error already holds its causes, so there is no source to follow.
impl std::error::Error for Error {}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Error::Source(e)
    }
}

impl From<Diagnostic> for Error {
    fn from(d: Diagnostic) -> Self {
        Error::Tree(d.into())
    }
}

impl From<Diagnostics> for Error {
    fn from(d: Diagnostics) -> Self {
        Error::Tree(d)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The game the workshop works against: its objects.package, the names read from it, its
/// colour options and the Sima compiler for trees written as Sima.
#[derive(Clone, Copy)]
pub struct Game<'a> {
    pub package: &'a Package,
    pub symbols: &'a PackageSymbols<'a>,
    pub colours: &'a ColourOptions,
    pub sima: Option<&'a dyn Sima>,
}

impl Game<'_> {
    fn build_options(&self, colours: bool) -> BuildOptions<'_> {
        BuildOptions {
            base: Some(self.symbols),
            sima: self.sima,
            colours: colours.then_some(self.colours),
        }
    }
}

/// An object of the game: its lead tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObject {
    pub guid: u32,
    pub group: u32,
    /// The lead OBJD's filename, then its catalog name if it has one.
    pub titles: Vec<String>,
}

impl GameObject {
    /// The OBJD filename.
    pub fn name(&self) -> &str {
        &self.titles[0]
    }
}

/// The objects of `resources` (lead tiles only), in key order, those of `group` if one is given.
pub fn objects(resources: &dyn Resources, group: Option<u32>) -> Vec<GameObject> {
    let mut objects = Vec::new();
    for key in resources.keys() {
        if key.type_id != TypeId::OBJD || group.is_some_and(|g| g != key.group) {
            continue;
        }
        let Some(objd) = resources.get(&key).and_then(|d| Objd::parse(&d).ok()) else {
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
        let catalog = resources
            .get(&ctss)
            .and_then(|d| StrTable::parse(&d).ok())
            .and_then(|t| {
                t.get_or_default(1, 0)
                    .map(|s| String::from_utf8_lossy(&s.value).into_owned())
            })
            .filter(|c| !c.is_empty());
        let mut titles = vec![filename_text(&objd.filename)];
        titles.extend(catalog.filter(|c| *c != titles[0]));
        objects.push(GameObject {
            guid: objd.guid(),
            group: key.group,
            titles,
        });
    }
    objects
}

/// The game object whose OBJD filename or catalog name matches `query`, ignoring case: the one
/// exact match, else the only partial one. With `group`, only that group's objects count.
pub fn find_object(game: &dyn Resources, query: &str, group: Option<u32>) -> Result<GameObject> {
    lookup(game, query, group, |o| o.guid)
}

/// Like [`find_object`], but several matches in one group count as one: the group's first.
fn find_group(game: &dyn Resources, query: &str, group: Option<u32>) -> Result<GameObject> {
    lookup(game, query, group, |o| o.group)
}

fn lookup(game: &dyn Resources, query: &str, group: Option<u32>, same: fn(&GameObject) -> u32) -> Result<GameObject> {
    let objects = objects(game, group);
    let needle = query.to_lowercase();
    let matching = |exact: bool| -> Vec<&GameObject> {
        let mut found: Vec<&GameObject> = objects
            .iter()
            .filter(|o| {
                o.titles.iter().any(|t| {
                    let t = t.to_lowercase();
                    if exact { t == needle } else { t.contains(&needle) }
                })
            })
            .collect();
        found.sort_by_key(|o| (same(o), o.guid));
        found.dedup_by_key(|o| same(o));
        found
    };
    let exact = matching(true);
    let found = if exact.len() == 1 { exact } else { matching(false) };
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(Error::NoMatch {
            query: query.to_owned(),
            group,
        }),
        many => Err(Error::Ambiguous {
            query: query.to_owned(),
            matches: many.iter().map(|o| (*o).clone()).collect(),
        }),
    }
}

/// The groups that come with the object in `group`: its own, and with `semiglobal`, the
/// semi-global library it uses, if any.
pub fn object_groups(game: &PackageSymbols, group: u32, semiglobal: bool) -> Vec<u32> {
    let mut groups = vec![group];
    if semiglobal {
        groups.extend(game.semiglobal_of(group));
    }
    groups
}

/// A game object's groups as a source tree that overrides them.
#[derive(Debug)]
pub struct Extracted {
    pub tree: SourceTree,
    pub object: GameObject,
    /// The groups the tree holds: the object's, then its semi-global's if asked for.
    pub groups: Vec<u32>,
}

/// The game object matching `query` (as [`find_object`] finds it, several objects of one group
/// counting as one) as a source tree that overrides its group and, with `semiglobal`, its
/// semi-global library. The manifest leaves resources the tree builds unchanged out of the
/// package.
pub fn extract(
    game: &Package,
    symbols: &PackageSymbols,
    query: &str,
    group: Option<u32>,
    semiglobal: bool,
) -> Result<Extracted> {
    let object = find_group(game, query, group)?;
    let groups = object_groups(symbols, object.group, semiglobal);
    let mut unpacked = unpack(
        game,
        &UnpackOptions {
            base: Some(symbols),
            groups: Some(&groups),
            sima: None,
        },
    )?;
    let mut manifest = Manifest::of(&unpacked.tree)?;
    manifest.omit_unchanged = true;
    unpacked
        .tree
        .files
        .insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    Ok(Extracted {
        tree: unpacked.tree,
        object,
        groups,
    })
}

/// GUIDs in use: the game's, never free, and user content's with the filename of the object
/// defining each. A user-content object with the filename a clone tile is about to get is most
/// likely an earlier build of the same clone, so its GUID stays free for that tile.
#[derive(Debug, Clone, Default)]
pub struct TakenGuids(BTreeMap<u32, Option<String>>);

impl TakenGuids {
    /// A GUID the game defines.
    pub fn insert_game(&mut self, guid: u32) {
        self.0.insert(guid, None);
    }

    /// A GUID user content defines for the object `filename`. A GUID under two names is never
    /// free.
    pub fn insert_user(&mut self, guid: u32, filename: &str) {
        let name = Some(filename.to_lowercase());
        let entry = self.0.entry(guid).or_insert_with(|| name.clone());
        if *entry != name {
            *entry = None;
        }
    }

    /// The GUID of every OBJD of `resources`, as the game's or as user content's.
    pub fn insert_objds(&mut self, resources: &dyn Resources, game: bool) {
        for key in resources.keys().into_iter().filter(|k| k.type_id == TypeId::OBJD) {
            if let Some(objd) = resources.get(&key).and_then(|d| Objd::parse(&d).ok()) {
                match game {
                    true => self.insert_game(objd.guid()),
                    false => self.insert_user(objd.guid(), &filename_text(&objd.filename)),
                }
            }
        }
    }

    /// Whether `guid` can go to the tile named `tile_name`.
    pub fn is_free(&self, guid: u32, tile_name: &str) -> bool {
        match self.0.get(&guid) {
            None => true,
            Some(Some(name)) => *name == tile_name.to_lowercase(),
            Some(None) => false,
        }
    }

    /// A GUID for tile `tile` of the object `name`, the tile named `tile_name`: the same name
    /// gives the same GUIDs, unless one is taken by another object.
    pub fn derive(&self, name: &str, tile: usize, tile_name: &str) -> u32 {
        derive_guid(name, tile, |g| self.is_free(g, tile_name))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Where the GUIDs in use come from: an index of the install and user content, or a scan of
/// their packages. Asked only when a GUID is to be chosen.
pub trait GuidSource {
    fn taken_guids(&self) -> anyhow::Result<TakenGuids>;
}

impl<F: Fn() -> anyhow::Result<TakenGuids>> GuidSource for F {
    fn taken_guids(&self) -> anyhow::Result<TakenGuids> {
        self()
    }
}

impl GuidSource for TakenGuids {
    fn taken_guids(&self) -> anyhow::Result<TakenGuids> {
        Ok(self.clone())
    }
}

/// FNV-1a, 32 bits.
fn fnv1a(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0x811C_9DC5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// A GUID for tile `tile` of the object `name`: a hash of the name and tile, salted until
/// `is_free` takes it.
pub fn derive_guid(name: &str, tile: usize, is_free: impl Fn(u32) -> bool) -> u32 {
    (0u32..)
        .map(|salt| {
            let mut key = format!("{}\0{tile}", name.to_lowercase());
            if salt > 0 {
                key += &format!("\0{salt}");
            }
            fnv1a(key.as_bytes())
        })
        .find(|&g| g != 0 && g != u32::MAX && is_free(g))
        .unwrap()
}

/// Whether `guid` can go to the tile `tile_name`: free in `taken` and no game object's.
fn is_free(game: &Game, taken: &TakenGuids, guid: u32, tile_name: &str) -> bool {
    taken.is_free(guid, tile_name) && game.symbols.object_key(guid).is_none()
}

/// What a clone is made from.
#[derive(Clone, Copy)]
pub enum Base<'a> {
    /// The game object with this lead GUID.
    Guid(u32),
    /// The game object [`find_object`] finds.
    Named { query: &'a str, group: Option<u32> },
    /// The one object a source tree builds, a game object's override or clone, whose edits come
    /// along.
    Tree(&'a SourceTree),
}

/// A clone to make.
#[derive(Clone, Copy)]
pub struct CloneOptions<'a> {
    pub base: Base<'a>,
    /// The OBJD filename and catalog name.
    pub name: &'a str,
    /// The catalog description.
    pub description: Option<&'a str>,
    /// The lead tile's GUID; by default derived from the name.
    pub guid: Option<u32>,
    pub recolors: Recolors,
    /// Fork every part at creation instead of inheriting it.
    pub deep: bool,
}

/// A tile of a clone and the base tile it comes from.
#[derive(Debug, Clone)]
pub struct ClonedTile {
    pub base: Tile,
    pub name: String,
    pub guid: u32,
}

/// A clone, made and built.
#[derive(Debug)]
pub struct NewObject {
    pub cloned: Cloned,
    pub base_group: u32,
    pub tiles: Vec<ClonedTile>,
    /// The build of the clone's tree: what it inherits, and its warnings.
    pub report: BuildReport,
}

/// A new object that inherits everything from its base but its GUIDs and name, each tile's
/// GUID free in `guids`, built to check it.
pub fn clone(game: &Game, options: &CloneOptions, guids: &dyn GuidSource) -> Result<NewObject> {
    let (base, from) = match options.base {
        Base::Guid(guid) => (guid, None),
        Base::Named { query, group } => (find_object(game.package, query, group)?.guid, None),
        Base::Tree(tree) => {
            let (guid, from) = tree_object(game, tree)?;
            (guid, Some(from))
        }
    };
    let (base_group, tiles) = inherit::base_object(game.symbols, base).ok_or(Error::NotAGameObject(base))?;
    let names = inherit::tile_names(options.name, &tiles);
    let mut taken = guids.taken_guids()?;
    let mut chosen = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let guid = match (i, options.guid) {
            (0, Some(g)) if !is_free(game, &taken, g, name) => return Err(Error::GuidTaken(g)),
            (0, Some(g)) => g,
            _ => derive_guid(options.name, i, |g| is_free(game, &taken, g, name)),
        };
        taken.insert_game(guid);
        chosen.push(guid);
    }
    let spec = CloneSpec {
        base,
        name: options.name,
        description: options.description,
        guids: &chosen,
        recolors: options.recolors,
        deep: options.deep,
        from: from.as_ref(),
        index: game.package.header.index_format(),
    };
    let cloned = inherit::clone_object(game.symbols, Some(game.colours), &spec)?;
    let report = build(&cloned.tree, &game.build_options(true))?.report;
    let tiles = tiles
        .into_iter()
        .zip(names)
        .zip(chosen)
        .map(|((base, name), guid)| ClonedTile { base, name, guid })
        .collect();
    Ok(NewObject {
        cloned,
        base_group,
        tiles,
        report,
    })
}

/// The lead GUID of the one object `tree` builds, and the resources the tree builds for it
/// under the game object's group.
fn tree_object(game: &Game, tree: &SourceTree) -> Result<(u32, BTreeMap<ResourceKey, Vec<u8>>)> {
    let built = build(tree, &game.build_options(false))?;
    let objds: Vec<(ResourceKey, Objd)> = built
        .resources
        .iter()
        .filter(|(k, _)| k.type_id == TypeId::OBJD)
        .filter_map(|(k, d)| Some((*k, Objd::parse(d).ok()?)))
        .collect();
    let groups: BTreeSet<u32> = objds.iter().map(|(k, _)| k.group).collect();
    let [group] = groups.iter().copied().collect::<Vec<_>>()[..] else {
        return Err(Error::ObjectGroups(groups.len()));
    };
    let (_, lead) = objds
        .iter()
        .find(|(_, o)| !is_secondary_tile(&o.fields))
        .ok_or(Error::NoLead)?;
    let guid = lead.guid();
    let base = game.symbols.object_key(guid).ok_or(Error::NotAGameObject(guid))?;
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

/// The inherited parts `parts` (`TYPE/INSTANCE` or a tree's name) of the folder `folder` of
/// `tree`, or with `all` every part still inherited, as files to write into the tree. A forked
/// tile OBJD of a clone gets a GUID free in `guids`. Empty when nothing is left to fork.
pub fn fork(
    game: &Game,
    tree: &SourceTree,
    folder: &str,
    parts: &[String],
    all: bool,
    guids: &dyn GuidSource,
) -> Result<Forked> {
    let folder = inherit::open_folder(tree, folder, game.symbols, Some(game.colours), game.sima)?;
    let mut keys = BTreeSet::new();
    if all {
        keys.extend(folder.unforked());
    }
    for part in parts {
        keys.extend(folder.resolve(part)?);
    }
    if keys.is_empty() {
        return Ok(Forked::default());
    }
    let keys: Vec<ResourceKey> = keys.into_iter().collect();
    let identity = fork_identity(game, &folder, &keys, guids)?;
    Ok(inherit::fork(
        tree,
        &folder.path,
        &folder.inheritance,
        &keys,
        identity.as_ref(),
        None,
        &folder.current,
        game.symbols,
    )?)
}

/// The game's resources `keys` (full keys) forked into `tree` as overrides: each key's group
/// gets a folder that inherits from the game's group, made if the tree has none, and the tree
/// gets a manifest if it has none. Building the tree then gives a package of what was edited,
/// since an override leaves out what is the game's own. Returns the files to write, new
/// folders' `group.toml` and the manifest among them.
pub fn fork_keys(game: &Game, tree: &SourceTree, keys: &[ResourceKey]) -> Result<Forked> {
    let mut working = SourceTree {
        files: tree.files.clone(),
    };
    let mut out = Forked::default();
    let mut new_files = BTreeMap::new();
    if !working.files.contains_key(MANIFEST) {
        let manifest = Manifest {
            index: game.package.header.index_format(),
            names: Names::Game,
            omit_unchanged: false,
        };
        new_files.insert(MANIFEST.to_owned(), manifest.to_toml().into_bytes());
    }
    let mut groups: BTreeMap<u32, Vec<ResourceKey>> = BTreeMap::new();
    for key in keys {
        if game.symbols.get(key).is_none() {
            return Err(Error::NotInTheGame(*key));
        }
        groups.entry(key.group).or_default().push(*key);
    }
    for (group, keys) in groups {
        let folder = match override_folder_of(&working, group)? {
            Some(folder) => folder,
            None => {
                let (folder, text) = inherit::override_folder(game.symbols, group)?;
                new_files.insert(format!("{folder}{GROUP_FILE}"), text.into_bytes());
                folder
            }
        };
        for (path, data) in &new_files {
            working.files.entry(path.clone()).or_insert_with(|| data.clone());
        }
        let opened = inherit::open_folder(&working, &folder, game.symbols, Some(game.colours), game.sima)?;
        let forked = inherit::fork(
            &working,
            &opened.path,
            &opened.inheritance,
            &keys,
            None,
            None,
            &opened.current,
            game.symbols,
        )?;
        working.files.extend(forked.files.clone());
        out.files.extend(forked.files);
        out.keys.extend(forked.keys);
    }
    out.files.extend(new_files);
    Ok(out)
}

/// The folder of `tree` overriding the game's group `group` that inherits from it, if there is
/// one; a folder holding the group that doesn't inherit is refused.
fn override_folder_of(tree: &SourceTree, group: u32) -> Result<Option<String>> {
    for (path, data) in &tree.files {
        let Some(folder) = path
            .strip_suffix(GROUP_FILE)
            .filter(|f| f.is_empty() || f.ends_with('/'))
        else {
            continue;
        };
        let (found, inherits) = read_group_file(path, data)?;
        match inherits {
            Some(_) if found == group => return Ok(Some(folder.to_owned())),
            None if found == group => {
                return Err(Error::NotInheriting {
                    group,
                    folder: folder.to_owned(),
                });
            }
            _ => {}
        }
    }
    Ok(None)
}

/// The identity forks of a clone's OBJDs and catalog strings take: the one its files give, with
/// a new GUID for each tile OBJD being forked that has none yet. `None` for an override, or a
/// clone without its lead's OBJD.
fn fork_identity(
    game: &Game,
    folder: &Folder,
    keys: &[ResourceKey],
    guids: &dyn GuidSource,
) -> Result<Option<Identity>> {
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
            return Err(Error::Unnamed {
                lead: tiles[0].instance,
            });
        }
        return Ok(None);
    };
    let names = inherit::tile_names(&identity.name, tiles);
    if !tiles
        .iter()
        .any(|t| needs(TypeId::OBJD, t.instance) && !identity.guids.contains_key(&t.guid))
    {
        return Ok(Some(identity));
    }
    let mut taken = guids.taken_guids()?;
    for (i, (tile, name)) in tiles.iter().zip(&names).enumerate() {
        if needs(TypeId::OBJD, tile.instance) && !identity.guids.contains_key(&tile.guid) {
            let guid = derive_guid(&identity.name, i, |g| is_free(game, &taken, g, name));
            taken.insert_game(guid);
            identity.guids.insert(tile.guid, guid);
        }
    }
    Ok(Some(identity))
}

/// What to revert.
#[derive(Clone, Copy)]
pub enum RevertTarget<'a> {
    /// A file of the tree, by its path.
    File(&'a str),
    /// A part (`TYPE/INSTANCE` or a tree's name) of the group folder `folder`.
    Part { folder: &'a str, part: &'a str },
}

/// The changes reverting makes to a tree.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reverted {
    /// The files reverted.
    pub reverted: Vec<String>,
    /// Files to delete: those, and their sidecars.
    pub delete: Vec<String>,
    /// Files to write instead, for a `group.toml` that stops forking its `semiglobal` key.
    pub write: BTreeMap<String, Vec<u8>>,
}

/// Reverts forked parts, so they are inherited again: in a folder that inherits, its fork files
/// go, or for its `group.toml`, the `semiglobal` key; in a tree that overrides the game
/// (`extract`), the files go and the game's copy applies again. Refuses files holding anything
/// not inherited, or a clone's tile OBJD.
pub fn revert(game: &Game, tree: &SourceTree, target: RevertTarget) -> Result<Reverted> {
    let (folder_path, file, part) = match target {
        RevertTarget::File(file) => {
            let folder = group_folder_of(tree, file).ok_or_else(|| Error::NotInGroupFolder(file.to_owned()))?;
            (folder, Some(file), file)
        }
        RevertTarget::Part { folder, part } => (folder_path(folder), None, part),
    };
    let group_path = format!("{folder_path}{GROUP_FILE}");
    let data = tree
        .files
        .get(&group_path)
        .ok_or_else(|| Error::NotInGroupFolder(folder_path.clone()))?;
    let (_, inherits) = read_group_file(&group_path, data)?;
    let mut reverted = Reverted::default();
    match inherits {
        Some(_) => {
            let folder = inherit::open_folder(tree, &folder_path, game.symbols, Some(game.colours), game.sima)?;
            let files = match file {
                Some(f) => vec![f.to_owned()],
                None => {
                    let keys = folder.resolve(part)?;
                    let files: BTreeSet<String> = keys.iter().filter_map(|k| folder.files.get(k).cloned()).collect();
                    if files.is_empty() {
                        return Err(Error::NotForked(part.to_owned()));
                    }
                    files.into_iter().collect()
                }
            };
            revert_forks(tree, &folder, &files, &mut reverted)?;
        }
        None => revert_override(game, tree, &folder_path, file, part, &mut reverted)?,
    }
    Ok(reverted)
}

/// A folder's path as the tree's keys start with it: with a trailing `/`, empty for the root.
fn folder_path(folder: &str) -> String {
    match folder.trim_end_matches('/') {
        "" => String::new(),
        p => format!("{p}/"),
    }
}

fn revert_forks(tree: &SourceTree, folder: &Folder, files: &[String], out: &mut Reverted) -> Result<()> {
    let group_path = format!("{}{GROUP_FILE}", folder.path);
    for file in files {
        let keys: Vec<ResourceKey> = folder
            .files
            .iter()
            .filter(|(_, f)| *f == file)
            .map(|(k, _)| *k)
            .collect();
        if keys.is_empty() {
            return Err(Error::BuildsNothing(file.clone()));
        }
        for key in &keys {
            let part = inherit::resource_token(key.type_id, key.instance);
            if !folder.inheritance.resources.contains_key(key) {
                return Err(Error::NotInherited {
                    file: file.clone(),
                    part,
                });
            }
            let tile = folder.inheritance.tiles.iter().any(|t| t.instance == key.instance);
            if !folder.inheritance.is_override && key.type_id == TypeId::OBJD && tile {
                return Err(Error::CarriesGuid(part));
            }
        }
        if *file == group_path {
            let text = std::str::from_utf8(&tree.files[file]).map_err(anyhow::Error::from)?;
            let edit = set_field(file, text, "semiglobal", None)?;
            out.write.insert(file.clone(), edit.apply(text).into_bytes());
        } else {
            remove(tree, file, out);
        }
        out.reverted.push(file.clone());
    }
    Ok(())
}

fn revert_override(
    game: &Game,
    tree: &SourceTree,
    folder: &str,
    file: Option<&str>,
    part: &str,
    out: &mut Reverted,
) -> Result<()> {
    let (origin, _) = file_resources(tree, game.sima)?;
    let files: BTreeSet<String> = match file {
        Some(f) => [f.to_owned()].into(),
        None => {
            let (type_id, instance) = inherit::parse_resource(part).ok_or_else(|| Error::NotAPart(part.to_owned()))?;
            origin
                .iter()
                .filter(|(k, p)| k.type_id == type_id && k.instance == instance && p.starts_with(folder))
                .map(|(_, p)| p.strip_suffix(SUFFIX).unwrap_or(p).to_owned())
                .collect()
        }
    };
    if files.is_empty() {
        return Err(Error::NoPart {
            folder: folder.to_owned(),
            part: part.to_owned(),
        });
    }
    for file in &files {
        let keys: Vec<&ResourceKey> = origin.iter().filter(|(_, p)| *p == file).map(|(k, _)| k).collect();
        if keys.is_empty() {
            return Err(Error::BuildsNothing(file.clone()));
        }
        if let Some(k) = keys.iter().find(|k| game.symbols.get(k).is_none()) {
            return Err(Error::NotAnOverride {
                file: file.clone(),
                key: **k,
            });
        }
    }
    for file in &files {
        remove(tree, file, out);
        out.reverted.push(file.clone());
    }
    Ok(())
}

/// Deletes a file of a tree and its sidecar.
fn remove(tree: &SourceTree, file: &str, out: &mut Reverted) {
    out.delete.push(file.to_owned());
    let sidecar = format!("{file}{SUFFIX}");
    if tree.files.contains_key(&sidecar) {
        out.delete.push(sidecar);
    }
}

/// The group folder (with its `/`) holding the file `path`: the deepest one with a `group.toml`.
pub fn group_folder_of(tree: &SourceTree, path: &str) -> Option<String> {
    tree.files
        .keys()
        .filter_map(|p| p.strip_suffix(GROUP_FILE))
        .filter(|f| path.starts_with(f))
        .max_by_key(|f| f.len())
        .map(str::to_owned)
}

/// Whether a folder of `tree` inherits.
pub fn inherits(tree: &SourceTree) -> bool {
    tree.files
        .iter()
        .filter(|(p, _)| p.ends_with(GROUP_FILE))
        .any(|(p, d)| matches!(read_group_file(p, d), Ok((_, Some(_)))))
}

/// Whether building `tree` needs the game: for names its manifest asks for, to leave out what
/// the game has, or for a folder that inherits. Colour options are needed only for the last.
pub fn needs_game(tree: &SourceTree) -> Result<bool> {
    let manifest = Manifest::of(tree)?;
    Ok(manifest.names == Names::Game || manifest.omit_unchanged || inherits(tree))
}

/// The colour options of the install at `game_dir`: the material overrides in each pack's
/// `Res/Catalog` and, with CEP installed, `Res/Sims3D/*MMAT*.package`; a later pack's copy of a
/// key replaces an earlier one's. User content is not read, so other creators' recolours are
/// not inherited.
pub fn colour_options(game_dir: &Path) -> Result<ColourOptions> {
    let mut colours = ColourOptions::default();
    for pack in find_uc_packs(game_dir) {
        let res = pack.data_dir.join("Res");
        let mut paths = packages_in_scan_order(&res.join("Catalog"), &[]);
        let sims3d = res.join("Sims3D");
        paths.extend(packages_in_scan_order(&sims3d, &[]).into_iter().filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            p.parent() == Some(sims3d.as_path()) && name.contains("mmat")
        }));
        for path in paths {
            let package = Package::open(&path)
                .map_err(|e| anyhow::Error::from(e).context(format!("reading {}", path.display())))?;
            if package.entries_of_type(TypeId::MMAT).next().is_some() {
                colours.add(&package);
            }
        }
    }
    Ok(colours)
}

#[cfg(test)]
mod tests;
