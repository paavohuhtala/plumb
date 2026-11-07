//! Object cloning: the answers of `GET /api/lineage` and the plans of `POST /api/clone`, `/api/fork`
//! and `/api/revert`, with the MCP tools of the same names. Design: `docs/object-cloning.md`.
//!
//! Folders and files are paths on disk; a file inside a source tree is named by its path in the
//! tree, with `/` separators. A key is `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex; a clone's own
//! group is `FFFFFFFF`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::UnknownValue;

/// What a folder that inherits inherits from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BaseKind {
    /// A game object, by its lead GUID.
    Object,
    /// A game group no object names, for an override of it.
    Group,
}

names!(BaseKind "base kind" {
    Object => "object",
    Group => "group",
});

/// Where a part of a folder comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PartStatus {
    /// No file of the folder builds it; it comes from the base.
    Inherited,
    /// A file of the folder replaces the base's copy.
    Forked,
    /// A file of the folder adds a resource the base doesn't have.
    Added,
}

names!(PartStatus "part status" {
    Inherited => "inherited",
    Forked => "forked",
    Added => "added",
});

/// A problem or warning about a file of a source tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TreeDiagnostic {
    /// The file's path in the tree.
    pub file: String,
    pub message: String,
}

/// `lineage`: what a folder of a source tree inherits, forks and adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct LineageRequest {
    /// A group folder of a source tree that inherits (`objects/retro-tv`), or a tree holding one.
    pub folder: String,
}

/// A group folder's lineage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Lineage {
    /// The tree's root.
    pub root: String,
    /// The folder's path in the tree, with a trailing `/`.
    pub folder: String,
    pub group: u32,
    pub base_kind: BaseKind,
    /// The base object's lead GUID, or the base group.
    pub base: u32,
    /// The game group the folder inherits from.
    pub base_group: u32,
    /// The folder overrides its base's own group instead of cloning it.
    pub is_override: bool,
    pub tiles: Vec<LineageTile>,
    /// Every resource of the folder's group, in key order.
    pub parts: Vec<LineagePart>,
    pub inherited: u32,
    pub forked: u32,
    pub added: u32,
    /// Forks whose base's copy has changed since they were made.
    pub drifted: u32,
    /// Trees of a clone naming the base's GUIDs, which still means the base.
    pub base_guid_refs: Vec<BaseGuidRef>,
    pub library: Option<LineageLibrary>,
    /// Whether the tree builds; when it doesn't, the trees and tables are missing from `parts`.
    pub builds: bool,
    /// The build's warnings about the folder's files, or its problems when it doesn't build.
    pub diagnostics: Vec<TreeDiagnostic>,
}

/// A tile of the base and the clone's GUID for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LineageTile {
    /// The OBJD instance, in the base and in the clone.
    pub instance: u32,
    pub base_guid: u32,
    /// The base tile's OBJD filename.
    pub base_name: String,
    /// The clone's GUID and OBJD filename; absent while the tile's OBJD is inherited.
    pub guid: Option<u32>,
    pub name: Option<String>,
}

/// A resource of the folder's group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LineagePart {
    /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in the folder's group.
    pub key: String,
    pub status: PartStatus,
    /// The file that builds it, in the tree; absent for an inherited part.
    pub file: Option<String>,
    /// The key URI of the base's copy in the game, and its content hash: set for an inherited or
    /// forked part. A colour option's is the swatch it was re-keyed from.
    pub base_key: Option<String>,
    pub base_hash: Option<String>,
    /// The hash of the base copy the fork was made from, as its sidecar records it. A file
    /// holding several resources has one hash for all of them.
    pub forked_from: Option<String>,
    /// The content hash of the fork as it builds.
    pub fork_hash: Option<String>,
    /// The base's copy has changed since the fork was made.
    pub drift: bool,
    /// The fork is the same as what it inherits.
    pub same: bool,
}

/// A node of a tree that names a GUID of the base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BaseGuidRef {
    pub key: String,
    /// The file that builds the tree; absent while it is inherited.
    pub file: Option<String>,
    pub node: u32,
    pub guid: u32,
}

/// The semi-global library the folder's group uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LineageLibrary {
    pub group: u32,
    pub name: Option<String>,
}

/// Which of the base's colour options a clone gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[ts(export)]
pub enum RecolorsChoice {
    /// Every one.
    #[default]
    All,
    /// Those marked as the default material.
    Default,
    None,
}

names!(RecolorsChoice "recolors" {
    All => "all",
    Default => "default",
    None => "none",
});

fn no() -> bool {
    false
}

/// `clone`: an object as a new object that inherits from it, written as a new source tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
pub struct CloneRequest {
    /// The base: text to find in object names (OBJD filename or catalog name), a
    /// `plumb:object/<guid>` URI, or a source tree holding one object, whose edits come along.
    pub base: String,
    /// The folder of the new source tree; it must not exist or be empty.
    pub out: String,
    /// The clone's name: OBJD filename and catalog name.
    pub name: String,
    /// The catalog description.
    pub description: Option<String>,
    /// The lead tile's GUID in hex; by default derived from the name.
    pub guid: Option<String>,
    /// The base's group in hex, when several objects match.
    pub group: Option<String>,
    /// Which of the base's colour options the clone gets (default all).
    #[serde(default)]
    #[ts(as = "Option<RecolorsChoice>", optional)]
    pub recolors: RecolorsChoice,
    /// Fork every part at creation instead of inheriting it.
    #[serde(default = "no")]
    #[ts(as = "Option<bool>", optional)]
    pub deep: bool,
    /// Plan the files without writing them.
    #[serde(default = "no")]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

/// `fork`: inherited parts as files of a folder, to edit them there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
pub struct ForkRequest {
    /// A group folder of a source tree that inherits, to fork its parts by `TYPE/INSTANCE`. Or a
    /// source tree's root, which need not exist, to fork the game's resources by full key: each
    /// key's group gets a folder that overrides it, and the tree builds a package of what was
    /// edited.
    pub folder: String,
    /// Parts to fork: `TYPE/INSTANCE` (`TTAB/81`) or a tree's name in a group folder; keys
    /// (`BHAV/7FD46CD0/105`) in a tree's root.
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub resources: Vec<String>,
    /// Fork every part still inherited; the clone becomes deep.
    #[serde(default = "no")]
    #[ts(as = "Option<bool>", optional)]
    pub all: bool,
    /// Plan the files without writing them.
    #[serde(default = "no")]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

/// `revert`: drop the tree's copy of parts, so they come from beneath again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[ts(export)]
pub struct RevertRequest {
    /// Files of a source tree, or with `folder`, parts (`TYPE/INSTANCE` or a tree's name). For a
    /// fork this restores inheritance; for an extracted override, the game's copy.
    pub paths: Vec<String>,
    /// The group folder the parts are in.
    pub folder: Option<String>,
    /// Plan the files without writing them.
    #[serde(default = "no")]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

/// What happens to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FileAction {
    Create,
    Replace,
    Delete,
}

names!(FileAction "file action" {
    Create => "create",
    Replace => "replace",
    Delete => "delete",
});

/// One file a plan writes or deletes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FileChange {
    /// The file's path in the tree.
    pub path: String,
    pub action: FileAction,
    /// What a created file holds, or a replaced file will; absent for a delete and for a file
    /// that isn't UTF-8.
    pub text: Option<String>,
    /// What a replaced file changes, as removed and added lines with their line numbers.
    pub diff: Option<String>,
    /// The size of the file after the change.
    pub bytes: u32,
}

/// A clone, planned or made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClonePlan {
    /// The new tree's root.
    pub root: String,
    pub files: Vec<FileChange>,
    /// The base's group.
    pub base_group: u32,
    /// The clone's tiles with their GUIDs.
    pub tiles: Vec<ClonedTile>,
    /// Resources the clone inherits.
    pub inherited: u32,
    /// Colour options it gets.
    pub recolors: u32,
    pub diagnostics: Vec<TreeDiagnostic>,
    /// The files are written; false for a dry run.
    pub applied: bool,
}

/// A tile of a clone and the base tile it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClonedTile {
    pub instance: u32,
    pub base_guid: u32,
    pub guid: u32,
    pub name: String,
}

/// A fork or a revert, planned or made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Plan {
    /// The source tree's root.
    pub root: String,
    pub files: Vec<FileChange>,
    /// What was forked, as `TYPE/INSTANCE` or key; what was reverted, as the files.
    pub parts: Vec<String>,
    pub diagnostics: Vec<TreeDiagnostic>,
    /// The files are written; false for a dry run.
    pub applied: bool,
}
