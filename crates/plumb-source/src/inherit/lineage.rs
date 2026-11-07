//! A folder's lineage: what it inherits, forks and adds, and where its base has moved since the
//! forks were made. Read by `plumb resource lineage`, the MCP tool and the daemon's route.

use std::collections::BTreeMap;

use plumb_core::{ResourceKey, TypeId};
use plumb_resources::bin::filename_text;
use plumb_resources::{Glob, Objd};

use super::{Base, BaseCopy, Folder, content_hash, fork_base, forked_from, guid_sites};
use crate::diag::Diagnostic;
use crate::symbols::PackageSymbols;
use crate::tree::{GROUP_FILE, SourceTree};
use crate::unpack::english_only;

/// Where a part of a folder comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartStatus {
    /// The folder has no file for it; it comes from the base.
    Inherited,
    /// A file of the folder replaces the base's copy.
    Forked,
    /// A file of the folder adds a resource the base doesn't have.
    Added,
}

/// A resource of the folder's group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Its key in the folder's group.
    pub key: ResourceKey,
    pub status: PartStatus,
    /// The file that builds it, for a fork or an addition.
    pub file: Option<String>,
    /// The base's copy now: its key in the game and its content hash. Set for an inherited or
    /// forked part.
    pub base: Option<BaseCopy>,
    /// The base copy the fork's sidecar says it was made from, as the hash `plumb fork` records
    /// for the file: the content hash of its one resource, else a hash of theirs.
    pub forked_from: Option<String>,
    /// The content hash of the fork as it builds, as 32 hex digits.
    pub fork_hash: Option<String>,
    /// The base's copy is not the one the fork was made from. Decided per file, so every part of
    /// a file shows it.
    pub drift: bool,
    /// The fork is the same as what it inherits.
    pub same: bool,
}

/// A tile of the base, and the clone's own GUID for it once the clone has the tile's OBJD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageTile {
    pub instance: u32,
    pub base_guid: u32,
    /// The base tile's OBJD filename.
    pub base_name: String,
    /// The clone's GUID and OBJD filename; `None` while the tile's OBJD is inherited.
    pub own: Option<(u32, String)>,
}

/// A node of a tree that names a GUID of the base, which still means the base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseGuidRef {
    pub key: ResourceKey,
    /// The file that builds the tree; `None` while it is inherited.
    pub file: Option<String>,
    pub node: u16,
    pub guid: u32,
}

/// The semi-global library the folder's group uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub group: u32,
    pub name: Option<String>,
}

/// What a folder that inherits is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    /// The folder's path in its tree, with a trailing `/`.
    pub folder: String,
    pub group: u32,
    pub base: Base,
    /// The game group the folder inherits from.
    pub base_group: u32,
    /// The folder overrides its base's own group instead of cloning it.
    pub is_override: bool,
    pub tiles: Vec<LineageTile>,
    /// Every resource of the folder's group, in key order.
    pub parts: Vec<Part>,
    /// Trees of a clone naming the base's GUIDs, whether inherited or its own.
    pub base_guid_refs: Vec<BaseGuidRef>,
    pub library: Option<Library>,
    /// Whether the tree builds; when it doesn't, the trees and tables are missing from `parts`.
    pub builds: bool,
    /// The build's warnings about the folder's files, or its problems when it doesn't build.
    pub diagnostics: Vec<Diagnostic>,
}

impl Lineage {
    /// The parts with `status`.
    pub fn with_status(&self, status: PartStatus) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(move |p| p.status == status)
    }

    /// The forks whose base has moved.
    pub fn drifted(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|p| p.drift)
    }
}

impl Folder {
    /// The folder's lineage in `tree`, against `game`.
    pub fn lineage(&self, tree: &SourceTree, game: &PackageSymbols) -> Lineage {
        let inheritance = &self.inheritance;
        let group_path = format!("{}{GROUP_FILE}", self.path);

        // A fork's sidecar covers the base copies of every resource its file holds.
        let mut hashes: BTreeMap<&str, Vec<[u8; 16]>> = BTreeMap::new();
        for (key, file) in &self.files {
            if let Some(base) = inheritance.bases.get(key) {
                hashes.entry(file).or_default().push(base.hash);
            }
        }
        let drift = |file: &str| -> (Option<String>, bool) {
            if file == group_path {
                return (None, false);
            }
            let recorded = forked_from(tree, file);
            let moved = match (&recorded, hashes.get(file)) {
                (Some(recorded), Some(now)) => *recorded != fork_base(now),
                _ => false,
            };
            (recorded, moved)
        };

        let mut keys: Vec<ResourceKey> = inheritance.resources.keys().chain(self.files.keys()).copied().collect();
        keys.sort();
        keys.dedup();
        let parts = keys
            .into_iter()
            .map(|key| {
                let base = inheritance.bases.get(&key).copied();
                let file = self.files.get(&key).cloned();
                let status = match (&file, base) {
                    (None, _) => PartStatus::Inherited,
                    (Some(_), Some(_)) => PartStatus::Forked,
                    (Some(_), None) => PartStatus::Added,
                };
                let (forked_from, drifted) = match (&file, status) {
                    (Some(f), PartStatus::Forked) => drift(f),
                    _ => (None, false),
                };
                let current = self.current.get(&key);
                let fork_hash = current.map(|d| plumb_core::hash::to_hex(&content_hash(d)));
                let same = match (status, current, inheritance.resources.get(&key)) {
                    (PartStatus::Forked, Some(built), Some(inherited)) => {
                        built == inherited || english_only(&key, inherited, true).is_some_and(|e| *built == e)
                    }
                    _ => false,
                };
                Part {
                    key,
                    status,
                    file,
                    base,
                    forked_from,
                    fork_hash,
                    drift: drifted,
                    same,
                }
            })
            .collect();

        let tiles = inheritance
            .tiles
            .iter()
            .map(|tile| {
                let key = ResourceKey::new(TypeId::OBJD, inheritance.group, tile.instance, 0);
                let own = self
                    .current
                    .get(&key)
                    .and_then(|d| Objd::parse(d).ok())
                    .map(|o| (o.guid(), filename_text(&o.filename)));
                LineageTile {
                    instance: tile.instance,
                    base_guid: tile.guid,
                    base_name: tile.filename.clone(),
                    own,
                }
            })
            .collect();

        let mut base_guid_refs = Vec::new();
        if !inheritance.is_override {
            let base_guids: Vec<u32> = inheritance.tiles.iter().map(|t| t.guid).collect();
            let trees = inheritance
                .resources
                .iter()
                .filter(|(k, _)| !self.current.contains_key(k))
                .chain(&self.current);
            for (key, data) in trees.filter(|(k, _)| k.type_id == TypeId::BHAV && k.group == inheritance.group) {
                for (node, guid) in guid_sites(data, &base_guids) {
                    base_guid_refs.push(BaseGuidRef {
                        key: *key,
                        file: self.files.get(key).cloned(),
                        node,
                        guid,
                    });
                }
            }
            base_guid_refs.sort_by_key(|r| (r.key, r.node));
        }

        let glob = self
            .current
            .iter()
            .chain(&inheritance.resources)
            .find(|(k, _)| k.type_id == TypeId::GLOB)
            .and_then(|(_, d)| Glob::parse(d).ok());
        let library = glob.and_then(|g| g.semiglobal_group()).map(|group| Library {
            group,
            name: game.semiglobal_name(group).map(str::to_owned),
        });

        Lineage {
            folder: self.path.clone(),
            group: inheritance.group,
            base: self.inherit.base,
            base_group: inheritance.base_group,
            is_override: inheritance.is_override,
            tiles,
            parts,
            base_guid_refs,
            library,
            builds: self.builds,
            diagnostics: self.diagnostics.clone(),
        }
    }
}
